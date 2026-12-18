import { DestroyRef, Service, computed, effect, inject, linkedSignal, signal } from '@angular/core'
import { debounceCallback } from '@signality/core/scheduling/debounce-callback'
import { FIND_LIMIT, RELATED_MAX_TEXT_BYTES, RELATED_MAX_TITLES } from '../../generated/activity'
import { findActivity, type DirectHit, type FindRow } from '../../models/find-activity'
import { ActivityDataService } from '../../services/activity-data.service'
import { ActivitySelection } from '../../services/activity-selection.service'
import { ActivityViewStateService } from '../../services/activity-view-state.service'
import { ActivityBackendClient } from '../../services/backend/backend-client'
import { RuntimeEnvironmentService } from '../../services/backend/runtime-environment.service'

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
  | (Results & { readonly kind: 'done'; readonly related: readonly FindRow[] })

/** Find has no URL of its own. Only an edit or explicit submission starts it. */
@Service({ autoProvided: false })
export class TimelineFind {
  private readonly view = inject(ActivityViewStateService)
  private readonly selection = inject(ActivitySelection)
  private readonly data = inject(ActivityDataService)
  private readonly runtime = inject(RuntimeEnvironmentService)
  private readonly client = inject(ActivityBackendClient)
  private readonly lifetime = inject(DestroyRef)

  private readonly scope = computed(() => {
    const query = this.view.searchQuery()
    if (!HAS_TEXT.test(query.trim()) || this.view.currentView() !== 'list') return null
    const snapshot = this.data.activitySnapshot()
    if (!snapshot) return null
    return {
      query,
      from: this.view.dateFrom(),
      to: this.view.dateTo(),
      snapshot,
      entries: this.selection.eligibleEntries(),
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
      if (previous.value.kind === 'waiting' || scope.snapshot.revision === old.snapshot.revision)
        return previous.value
      return this.search(scope)
    },
  })
  readonly active = computed(() => this.attempt() !== null)
  readonly results = computed(() => {
    const attempt = this.attempt()
    return attempt?.kind === 'waiting' ? null : attempt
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
    const query = scope.query.trim()
    const { direct, ambiguousPrefix, idOnly, relatedCandidates } = findActivity(
      scope.entries,
      scope.active,
      query
    )
    const results = { direct, ambiguousPrefix }
    if (!this.runtime.isTauri() || idOnly || direct.length === FIND_LIMIT) {
      return { ...results, kind: 'done', related: [] }
    }
    if (
      query.length > RELATED_MAX_TEXT_BYTES ||
      encoder.encode(query).length > RELATED_MAX_TEXT_BYTES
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
    // Earlier winners go first, preserving chronological ties. Rows already below fifth
    // can never enter the top five when more rows are added.
    const batch = async (): Promise<void> => {
      const { indices } = await this.client.findRelated({ query, titles })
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
      if (rows.length > winners.length) await batch()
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
