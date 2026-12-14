import { computed, effect, inject, linkedSignal, type Signal, untracked } from '@angular/core'
import { applyEach, disabled, form, validate } from '@angular/forms/signals'
import type { ConnectionKey } from '../../../providers/connection'
import { ActivityDataService } from '../../../services/activity-data.service'
import { RuntimeEnvironmentService } from '../../../services/backend/runtime-environment.service'
import { secretStoreLine } from './secret-store-line'
import {
  type BoolField,
  type DraftForm,
  type ListField,
  type SecretField,
  type SingleField,
  type SourceDraft,
  draftOf,
  formOf,
  isSecretField,
  isSwitchOn,
  sameDraft,
  saveRequestOf,
  switchEdit,
} from './source-draft-request'
import { SourceDrafts } from './source-drafts.service'
import { SourceOperations } from './source-operations'
import { SourceRecovery } from './source-recovery'

type Edit = DraftForm & { readonly basedOn: string | null }

/** One form for the connection on screen. Only its changes survive leaving the pane. */
export class SourceEditor {
  private readonly data = inject(ActivityDataService)
  private readonly desktop = inject(RuntimeEnvironmentService).isTauri()
  readonly drafts = inject(SourceDrafts)
  readonly operations = new SourceOperations()
  readonly recovery: SourceRecovery = new SourceRecovery(this.key, this.desktop, () => this.draft())
  readonly fields = computed(() => this.recovery.read()?.state?.fields ?? [])
  readonly secretStoreLine = computed(() => {
    const info = this.data.secretStore()
    return info && this.fields().some(isSecretField) ? secretStoreLine(info) : null
  })

  readonly saving = computed(() => this.operations.isRunning(this.key(), 'save'))
  readonly removing = computed(() => this.operations.isRunning(this.key(), 'remove'))
  readonly rechecking = computed(() => this.operations.isRunning(this.key(), 'recheck'))
  readonly recheckError = computed(
    () => this.operations.failure(this.key(), 'recheck')?.message ?? null
  )
  readonly error = computed(() => {
    const key = this.key()
    const failure =
      this.recovery.loadFailure() ??
      this.recovery.checkFailure() ??
      this.operations.failure(key, 'save') ??
      this.operations.failure(key, 'remove')
    return failure?.message ?? null
  })
  readonly screen = computed(() => {
    if (!this.desktop) return 'web'
    if (this.recovery.loading()) return 'loading'
    if (this.recovery.read()?.removed) return 'removed'
    if (!this.recovery.read()?.state && this.error()) return 'failed'
    return 'edit'
  })

  private readonly edit = linkedSignal<Edit>(() => {
    const read = this.recovery.read()
    if (!read?.state) {
      return { label: '', values: {}, switches: {}, lists: {}, resets: new Set(), basedOn: null }
    }
    const saved = this.drafts.get(read.key)
    const inputs = formOf(read.state, saved)
    // An uncertain save may already have applied every edit. Start the next one on this read.
    const pending = saved && saveRequestOf(read.state, draftOf(read.state, inputs, saved.basedOn))
    return { ...inputs, basedOn: saved && pending ? saved.basedOn : read.revision }
  })

  readonly draft = computed<SourceDraft | null>(
    () => {
      const state = this.recovery.read()?.state
      const edit = this.edit()
      return state && edit.basedOn !== null ? draftOf(state, edit, edit.basedOn) : null
    },
    { equal: (a, b) => (a && b ? sameDraft(a, b) : a === b) }
  )

  readonly request = computed(() => {
    const state = this.recovery.read()?.state
    const draft = this.draft()
    return state && draft ? saveRequestOf(state, draft) : null
  })

  readonly form = form(
    this.edit,
    path => {
      disabled(path, { when: () => this.saving() })
      validate(path.label, () => this.recovery.issueAt({ kind: 'label' }))
      applyEach(path.values, item => {
        validate(item, ({ key }) => this.recovery.issueAt({ kind: 'value', key: key() }))
      })
      applyEach(path.lists, list => {
        applyEach(list, item => {
          validate(item, ({ value, pathKeys }) => {
            if (value().trim() === '') return undefined
            // Rust numbers only non-blank rows. The full path is lists, field key, row.
            const [, key = '', row = ''] = pathKeys()
            const rows = this.lists()[key] ?? []
            const index = rows.slice(0, Number(row)).filter(text => text.trim() !== '').length
            return this.recovery.issueAt({ kind: 'item', key, index })
          })
        })
      })
    },
    {
      submission: {
        // Angular serializes actions for the entire form. Only the connection being saved waits.
        action: async () => {
          this.submit()
        },
      },
    }
  )

  readonly dirty = computed(() => this.request() !== null)
  readonly canSave = computed(
    () =>
      this.screen() === 'edit' &&
      !this.saving() &&
      !this.removing() &&
      this.dirty() &&
      !this.recovery.hasIssues() &&
      this.form().valid()
  )
  readonly canRemove = computed(
    () => !!this.recovery.read()?.state && !this.saving() && !this.removing()
  )
  readonly canDiscard = computed(() => this.dirty() && !this.saving())
  readonly lists = computed(() => this.edit().lists)
  readonly labelError = computed(() => this.form.label().errors()[0]?.message ?? null)

  constructor(
    private readonly key: Signal<ConnectionKey>,
    private readonly submit: () => void
  ) {
    effect(() => {
      const draft = this.draft()
      if (!draft) return
      const key = this.key()
      if (!this.dirty()) {
        this.drafts.delete(key)
        return
      }
      const revision = this.drafts.set(key, draft)
      untracked(() => this.recovery.rememberConflict(key, revision))
    })
  }

  checkDraft(): void {
    const request = this.request()
    if (request && !this.saving() && !this.removing()) void this.recovery.checkDraft(request)
  }

  keepMyChanges(): void {
    const basedOn = this.recovery.keepMyChanges()
    if (basedOn !== null) this.edit.update(edit => ({ ...edit, basedOn }))
  }

  discard(): void {
    const read = this.recovery.read()
    if (!read?.state) return
    this.drafts.delete(read.key)
    this.form().reset({ ...formOf(read.state), basedOn: read.revision })
  }

  listItemError(key: string, index: number): string | null {
    return this.form.lists[key][index]().errors()[0]?.message ?? null
  }

  isListReset(field: ListField): boolean {
    return this.edit().resets.has(field.key)
  }

  addListItem(field: ListField): void {
    const list = this.form.lists[field.key]()
    list.value.update(rows => [...rows, ''])
  }

  removeListItem(field: ListField, index: number): void {
    const list = this.form.lists[field.key]()
    list.value.update(rows => rows.filter((_, i) => i !== index))
  }

  resetList(field: ListField, reset: boolean): void {
    this.edit.update(edit => {
      const resets = new Set(edit.resets)
      if (reset) resets.add(field.key)
      else resets.delete(field.key)
      return { ...edit, resets }
    })
  }

  clearSecret(field: SecretField): void {
    this.form.values[field.key]().value.set(null)
  }

  isSecretFieldSet(field: SingleField): boolean {
    return field.shape === 'secret' && field.isSet && this.edit().values[field.key] !== null
  }

  switchOn(field: BoolField): boolean {
    return isSwitchOn(field, this.edit().switches[field.key])
  }

  setSwitch(field: BoolField, on: boolean): void {
    const edit = switchEdit(field, on)
    this.edit.update(model => ({ ...model, switches: { ...model.switches, [field.key]: edit } }))
  }

  fieldError(key: string): string | null {
    if (!(key in this.edit().values)) {
      return this.recovery.issueAt({ kind: 'value', key })?.message ?? null
    }
    const [error] = this.form.values[key]().errors()
    return error?.kind === 'parse' ? 'Enter a whole number.' : (error?.message ?? null)
  }
}
