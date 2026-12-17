import {
  computed,
  DestroyRef,
  effect,
  inject,
  linkedSignal,
  resource,
  signal,
  type Signal,
} from '@angular/core'
import type {
  ProviderConfigCheckResponseDto,
  ProviderConfigConnectionStateDto,
  ProviderConfigFieldIssueDto,
  ProviderConfigFieldRefDto,
  ProviderConfigFieldStateDto,
  ProviderConfigSaveRequestDto,
  ProviderConfigSnapshotDto,
  WebFixAction,
} from '../../../generated/activity'
import { type ConnectionKey, connectionKey } from '../../../providers/connection'
import { ActivityDataService } from '../../../services/activity-data.service'
import { ConnectionSettings } from '../../../services/connection-settings.service'
import { type Failure, FailureError, failureOf } from '../../../services/failure'
import { readOnHost } from '../../../services/read-on-host'
import { draftOf, formOf, saveRequestOf, type SourceDraft } from './source-draft-request'
import { SourceDrafts } from './source-drafts.service'

type CheckResult =
  | ({ readonly kind: 'issues' } & ProviderConfigCheckResponseDto)
  | { readonly kind: 'failed'; readonly failure: Failure }

interface SourceRead {
  readonly key: ConnectionKey
  readonly epoch: string | null
  readonly revision: string
  readonly state: ProviderConfigConnectionStateDto | null
  readonly recovery: CheckResult | null
  readonly removed: boolean
}

function selected(key: ConnectionKey, snapshot: ProviderConfigSnapshotDto): SourceRead['state'] {
  return snapshot.connections.find(row => connectionKey(row.connection) === key) ?? null
}

/**
 * A check belongs to one draft on one read of the selected connection. Conflicts and uncertain
 * saves use the same reread. Only the remaining edits are checked, still against their original
 * base. A check never writes anything, including when a secret's value cannot be compared.
 */
export class SourceRecovery {
  private readonly destroyRef = inject(DestroyRef)
  private readonly data = inject(ActivityDataService)
  private readonly settings = inject(ConnectionSettings)
  private readonly drafts = inject(SourceDrafts)

  constructor(
    private readonly key: Signal<ConnectionKey>,
    private readonly desktop: boolean,
    private readonly draft: () => SourceDraft | null
  ) {
    // A check or conflict from a previous host cannot authorize a rebase here.
    effect(() => {
      const read = this.read()
      if (read && read.epoch !== this.data.hostEpoch() && !this.loading()) this.reload()
    })
  }

  // A return to a connection reads it again. Keep only the local revision needing a check.
  private readonly recoveries = new Map<ConnectionKey, number>()
  private readonly refresh = signal(0)
  private latestCheck = 0
  private snapshotReads = 0

  get reads(): number {
    return this.snapshotReads
  }

  private readonly config = resource({
    params: () => (this.desktop ? { key: this.key(), refresh: this.refresh() } : undefined),
    loader: async ({ params: { key }, abortSignal }): Promise<SourceRead> => {
      try {
        const read = await readOnHost(this.data.hostEpoch, async () => {
          abortSignal.throwIfAborted()
          const epoch = this.data.hostEpoch()
          const snapshot = await this.settings.loadProviderConfig()
          const state = selected(key, snapshot)
          const base = { key, epoch, revision: snapshot.revision, state }
          const revision = this.recoveries.get(key)
          const draft = this.drafts.get(key)
          if (
            abortSignal.aborted ||
            this.data.hostEpoch() !== epoch ||
            revision === undefined ||
            revision !== this.drafts.revisionOf(key) ||
            !draft
          ) {
            return { ...base, recovery: null, removed: false }
          }
          if (!state) return { ...base, recovery: null, removed: true }
          const remaining = draftOf(state, formOf(state, draft), draft.basedOn)
          const request = saveRequestOf(state, remaining)
          const result = request && (await this.check(request))
          const recovery = revision === this.drafts.revisionOf(key) ? result : null
          return { ...base, recovery, removed: false }
        })
        this.snapshotReads++
        return read
      } catch (error) {
        throw new FailureError(failureOf(error, 'Failed to load provider settings.'))
      }
    },
  })

  readonly loading = this.config.isLoading
  readonly loadFailure = computed(() => {
    const error = this.config.error()
    if (error === undefined) return null
    return error instanceof FailureError ? error.failure : failureOf(error)
  })
  readonly read = computed(() => (this.config.hasValue() ? this.config.value() : null))

  reload(): void {
    // Replace even a still-pending read that started before the save was answered.
    this.refresh.update(id => id + 1)
  }

  install(key: ConnectionKey, snapshot: ProviderConfigSnapshotDto): void {
    this.recoveries.delete(key)
    this.config.set({
      key,
      epoch: this.data.hostEpoch(),
      revision: snapshot.revision,
      state: selected(key, snapshot),
      recovery: null,
      removed: false,
    })
  }

  /** A mutation may itself cause a conflict in a blur check that has yet to answer. */
  invalidateCheck(): void {
    this.latestCheck++
  }

  begin(key: ConnectionKey, revision: number | undefined): void {
    if (revision !== undefined && this.drafts.revisionOf(key) === revision) {
      this.recoveries.set(key, revision)
    }
    if (this.key() === key) this.reload()
  }

  /** If the reread satisfied part of a draft, its remaining edits get a new local revision. */
  rememberConflict(key: ConnectionKey, revision: number): void {
    if (this.conflicted()) this.recoveries.set(key, revision)
  }

  /** Only the conflict on screen can authorize rebasing onto this read. */
  keepMyChanges(): string | null {
    const read = this.read()
    if (!read?.state || !this.conflicted() || this.connectionIssue()?.problem === 'removed') {
      return null
    }
    this.recoveries.delete(read.key)
    this.result.set(null)
    return read.revision
  }

  private readonly current = computed(() => ({
    read: this.read(),
    epoch: this.data.hostEpoch(),
    draft: this.draft(),
  }))

  private readonly result = linkedSignal({
    source: this.current,
    computation: (now, previous): CheckResult | null => {
      if (now.read === null || now.read.epoch !== now.epoch) return null
      return previous?.source.read === now.read ? null : now.read.recovery
    },
  })

  private async check(request: ProviderConfigSaveRequestDto): Promise<CheckResult> {
    try {
      return { kind: 'issues', ...(await this.settings.checkProviderConfig(request)) }
    } catch (error) {
      return { kind: 'failed', failure: failureOf(error, 'Checking the settings failed.') }
    }
  }

  async checkDraft(request: ProviderConfigSaveRequestDto): Promise<void> {
    const current = this.current()
    const { read, draft, epoch } = current
    if (!read || read.epoch !== epoch || !draft || this.conflicted() || this.loading()) return
    const id = ++this.latestCheck
    const revision = this.drafts.set(read.key, draft)
    const result = await this.check(request)
    if (
      this.destroyRef.destroyed ||
      id !== this.latestCheck ||
      current !== this.current() ||
      revision !== this.drafts.revisionOf(read.key)
    )
      return
    if (result.kind === 'issues' && result.issues.some(issue => issue.problem !== 'invalid')) {
      this.begin(read.key, revision)
    } else {
      this.result.set(result)
    }
  }

  readonly checkFailure = computed(() => {
    const result = this.result()
    return result?.kind === 'failed' ? result.failure : null
  })

  private readonly issues = computed<readonly ProviderConfigFieldIssueDto[]>(() => {
    const result = this.result()
    return result?.kind === 'issues' ? result.issues : []
  })
  readonly connectionIssue = computed(
    () => this.issues().find(issue => issue.field.kind === 'connection') ?? null
  )
  readonly conflicted = computed(() => this.issues().some(issue => issue.problem !== 'invalid'))
  readonly hasIssues = computed(() => this.issues().length > 0)

  fieldFixAction(field: ProviderConfigFieldStateDto, dirty: boolean): WebFixAction | undefined {
    if (field.shape !== 'secret' || this.read()?.epoch !== this.data.hostEpoch()) return undefined
    const saved = field.fixAction
    if (saved?.kind === 'feedHelp' || !dirty) return saved
    if (this.conflicted()) return undefined
    const result = this.result()
    const fix = result?.kind === 'issues' ? result.fieldFix : undefined
    return fix?.key === field.key ? fix.action : undefined
  }

  /** A field's issue, as its validator reports it; a change elsewhere says what it is now. */
  issueAt(at: ProviderConfigFieldRefDto): { kind: string; message: string } | undefined {
    const issue = this.issues().find(({ field }) => sameField(field, at))
    if (issue === undefined) return undefined
    const now = issue.problem === 'changed' ? this.currentValueOf(at) : null
    return {
      kind: 'providerConfigValue',
      message: now ? `${issue.message} Now: ${now}.` : issue.message,
    }
  }

  /** What a field holds in the snapshot on screen, for people; a secret only as set or not. */
  private currentValueOf(at: ProviderConfigFieldRefDto): string | null {
    const state = this.read()?.state ?? null
    if (state === null) return null
    if (at.kind === 'label') return state.label
    if (at.kind !== 'value') return null
    const field = state.fields.find(({ key }) => key === at.key)
    if (field === undefined) return null
    if (field.shape === 'list') return field.items.join(', ') || 'none'
    if (field.shape === 'secret') return field.isSet ? 'set' : 'not set'
    return field.value ?? 'not set'
  }
}

function sameField(a: ProviderConfigFieldRefDto, b: ProviderConfigFieldRefDto): boolean {
  switch (a.kind) {
    case 'label':
      return b.kind === 'label'
    case 'value':
      return b.kind === 'value' && a.key === b.key
    case 'item':
      return b.kind === 'item' && a.key === b.key && a.index === b.index
    case 'connection':
      return b.kind === 'connection'
  }
}
