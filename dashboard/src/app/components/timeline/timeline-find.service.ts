import { DestroyRef, Service, computed, effect, inject, linkedSignal, signal } from '@angular/core'
import { debounceCallback } from '@signality/core/scheduling/debounce-callback'
import {
  FIND_LIMIT,
  RELATED_MAX_TEXT_BYTES,
  RELATED_MAX_TITLES,
  type FindIntent,
} from '../../generated/activity'
import {
  findActivity,
  findDate,
  intentRows,
  type DirectHit,
  type FindRow,
} from '../../models/find-activity'
import { ActivityDataService } from '../../services/activity-data.service'
import { ActivitySelection, groupByDay } from '../../services/activity-selection.service'
import { ActivityViewStateService } from '../../services/activity-view-state.service'
import { ActivityBackendClient } from '../../services/backend/backend-client'
import { SmartSuggestions } from '../../services/smart-suggestions.service'

const encoder = new TextEncoder()
// Match Rust's whitespace check, including U+0085 which JS trim() leaves behind.
const HAS_TEXT = /\P{White_Space}/u

interface Results {
  readonly direct: readonly DirectHit[]
  readonly ambiguousPrefix: boolean
}

interface Pending extends Results {
  readonly kind: 'pending'
  readonly query: string
  readonly candidates: Iterable<FindRow>
}

type Answer =
  | Pending
  | (Results & { readonly kind: 'unavailable' | 'tooLong' })
  | (Results & {
      readonly kind: 'done'
      readonly intent?: FindIntent
      readonly related: readonly FindRow[]
    })

/** Find has no URL of its own. Only an edit or explicit submission starts it. */
@Service({ autoProvided: false })
export class TimelineFind {
  private readonly view = inject(ActivityViewStateService)
  private readonly selection = inject(ActivitySelection)
  private readonly data = inject(ActivityDataService)
  private readonly suggestions = inject(SmartSuggestions)
  private readonly client = inject(ActivityBackendClient)
  private readonly lifetime = inject(DestroyRef)

  private readonly scope = computed(() => {
    const query = this.view.searchQuery()
    if (!HAS_TEXT.test(query.trim()) || this.view.currentView() !== 'list') return null
    const snapshot = this.data.activitySnapshot()
    if (!snapshot) return null
    const from = this.view.dateFrom()
    const to = this.view.dateTo()
    const date = findDate(query, from, to)
    const entries = this.selection.eligibleEntries()
    return {
      query,
      from,
      to,
      date,
      snapshot,
      smart: this.suggestions.enabled(),
      entries: date ? entries.filter(entry => entry.dayKey === date.day) : entries,
      active: this.view.activeConnections(),
    }
  })

  // Provider status alone leaves the search intact. New activity in the same scope
  // replaces the answer synchronously so late replies cannot update it.
  private readonly attempt = linkedSignal<
    ReturnType<typeof this.scope>,
    Answer | { kind: 'waiting' } | null
  >({
    source: this.scope,
    computation: (scope, previous) => {
      const old = previous?.source
      if (!scope || !old || !previous?.value) return null
      if (
        scope.query !== old.query ||
        scope.from !== old.from ||
        scope.to !== old.to ||
        scope.snapshot.epoch !== old.snapshot.epoch ||
        scope.snapshot.authority !== old.snapshot.authority ||
        scope.snapshot.request !== old.snapshot.request ||
        scope.active.size !== old.active.size ||
        [...scope.active].some(key => !old.active.has(key))
      )
        return null
      if (
        previous.value.kind === 'waiting' ||
        (scope.smart === old.smart && scope.snapshot.revision === old.snapshot.revision)
      )
        return previous.value
      return this.search(scope)
    },
  })
  readonly results = computed(() => {
    const attempt = this.attempt()
    return attempt?.kind === 'waiting' ? null : attempt
  })
  readonly date = computed(() => (this.attempt() ? this.scope()?.date : undefined))
  readonly hits = computed<readonly DirectHit[]>(() => {
    const result = this.results()
    if (!result) return []
    return result.kind === 'done' ? [...result.direct, ...result.related] : result.direct
  })
  readonly active = computed(() => {
    const result = this.attempt()
    return (
      !!result &&
      (result.kind !== 'done' || !!result.intent || !!this.date() || this.hits().length > 0)
    )
  })

  // Keep the Timeline's day order and render each matching event once. Export stays literal.
  readonly groups = computed(() => {
    const scope = this.scope()
    if (!scope || (!this.date() && !this.hits().length)) return this.selection.groupedByDay()
    const keys = new Set(this.hits().map(row => row.trackKey))
    if (!this.date()) {
      for (const row of this.selection.filteredEntries()) keys.add(row.trackKey)
    }
    return groupByDay(scope.entries.filter(row => keys.has(row.trackKey)))
  })

  private readonly invoking = signal(false)
  readonly busy = this.invoking.asReadonly()
  private readonly later = debounceCallback((waiting: { kind: 'waiting' }) => {
    if (this.attempt() === waiting) this.submit()
  }, 180)

  constructor() {
    // An invoke cannot be aborted. Keep its slot until completion, with only the latest
    // pending attempt waiting to take it, even when the previous one timed out.
    effect(() => {
      const current = this.results()
      if (current?.kind === 'pending' && !this.invoking()) void this.rank(current)
    })
    effect(onCleanup => {
      const current = this.results()
      if (current?.kind !== 'pending') return
      // Signality has no cancellable one-shot timer spanning queue time and all IPC batches.
      const timer = setTimeout(() => this.unavailable(current), 3000)
      onCleanup(() => clearTimeout(timer))
    })
  }

  edit(query: string): void {
    this.view.setSearchQuery(query)
    if (!this.scope()) return this.dismiss()
    const waiting = { kind: 'waiting' } as const
    this.attempt.set(waiting)
    this.later(waiting)
  }

  dismiss(): void {
    this.attempt.set(null)
  }

  submit(): void {
    const scope = this.scope()
    const current = this.results()
    if (!scope || (current && (current.kind !== 'unavailable' || this.invoking()))) return
    this.attempt.set(this.search(scope))
  }

  private search(scope: NonNullable<ReturnType<typeof this.scope>>): Answer {
    const original = scope.query.trim()
    const query = scope.date?.query ?? original
    if (scope.date && (!scope.entries.length || !query)) {
      return {
        kind: 'done',
        intent: 'overview',
        ambiguousPrefix: false,
        related: [],
        direct: intentRows('overview', scope.entries, scope.active, ''),
      }
    }
    const { direct, ambiguousPrefix, idOnly, relatedCandidates } = findActivity(
      scope.entries,
      scope.active,
      query,
      scope.smart
    )
    const results = { direct, ambiguousPrefix }
    if (!scope.smart || idOnly || direct.length === FIND_LIMIT) {
      return { ...results, kind: 'done', related: [] }
    }
    if (
      original.length > RELATED_MAX_TEXT_BYTES ||
      encoder.encode(original).length > RELATED_MAX_TEXT_BYTES
    )
      return { ...results, kind: 'tooLong' }
    return { ...results, kind: 'pending', query, candidates: relatedCandidates() }
  }

  async open(row: FindRow): Promise<void> {
    if (!this.shows(row) || !(await this.view.flushQuery())) return
    if (this.shows(row)) await this.view.openEvent(row.trackKey)
  }

  private shows(row: FindRow): boolean {
    const result = this.results()
    return (
      !this.lifetime.destroyed &&
      !!result &&
      !this.view.detailsOpen() &&
      !this.view.settings() &&
      (result.direct.includes(row) || (result.kind === 'done' && result.related.includes(row)))
    )
  }

  private current(attempt: Pending): boolean {
    return !this.lifetime.destroyed && this.attempt() === attempt
  }

  private unavailable(attempt: Pending): void {
    if (!this.current(attempt)) return
    const { direct, ambiguousPrefix } = attempt
    this.attempt.set({ kind: 'unavailable', direct, ambiguousPrefix })
  }

  private async rank(attempt: Pending): Promise<void> {
    this.invoking.set(true)
    const { direct, ambiguousPrefix, query } = attempt
    const bytes = new Uint8Array(RELATED_MAX_TEXT_BYTES)
    const decoder = new TextDecoder()
    let rows: FindRow[] = []
    let titles: string[] = []
    let winners: FindRow[] = []
    let sent = false
    // Earlier winners go first, preserving chronological ties. Rows already below fifth
    // can never enter the top five when more rows are added.
    const batch = async (): Promise<void> => {
      sent = true
      const answer = await this.client.findRelated({ query, titles })
      if (!this.current(attempt)) return
      if ('intent' in answer) {
        const scope = this.scope()
        if (!scope) return
        // Preserve literal hits (including names and titles such as “Hello world”).
        if (direct.length) {
          this.attempt.set({ kind: 'done', direct, ambiguousPrefix, related: [] })
        } else {
          const intent = answer.intent
          const hits = intentRows(intent, scope.entries, scope.active, query)
          this.attempt.set({ kind: 'done', intent, direct: hits, ambiguousPrefix, related: [] })
        }
        return
      }
      const { indices } = answer
      winners = indices.map(i => rows[i])
      rows = [...winners]
      titles = indices.map(i => titles[i])
    }
    try {
      for (const row of attempt.candidates) {
        const { written } = encoder.encodeInto(row.title.trim(), bytes)
        const title = decoder.decode(bytes.subarray(0, written))
        if (!HAS_TEXT.test(title)) continue
        rows.push(row)
        titles.push(title)
        if (rows.length === RELATED_MAX_TITLES) {
          await batch()
          if (!this.current(attempt)) return
        }
      }
      if (rows.length > winners.length || (!sent && !direct.length)) await batch()
      if (!this.current(attempt)) return
      const related = winners.slice(0, FIND_LIMIT - direct.length)
      this.attempt.set({ kind: 'done', direct, ambiguousPrefix, related })
    } catch {
      this.unavailable(attempt)
    } finally {
      this.invoking.set(false)
    }
  }
}
