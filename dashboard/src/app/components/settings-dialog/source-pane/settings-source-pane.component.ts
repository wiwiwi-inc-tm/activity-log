import { Component, computed, DestroyRef, inject, input, output } from '@angular/core'
import { FormField, FormRoot } from '@angular/forms/signals'
import { MatDialog } from '@angular/material/dialog'
import { MatFormFieldModule } from '@angular/material/form-field'
import { MatInputModule } from '@angular/material/input'
import { MatSlideToggleModule } from '@angular/material/slide-toggle'
import { MatIconModule } from '@angular/material/icon'
import { AutoAnimateDirective } from '../../auto-animate/auto-animate.directive'
import { FeedbackComponent } from '../../feedback/feedback.component'
import { IconButtonComponent } from '../../button/icon-button.component'
import { ButtonComponent } from '../../button/button.component'
import { ProviderFixActionComponent } from '../provider-fix-action.component'
import type { ProviderConfigFieldStateDto } from '../../../generated/activity'
import type { ConnectionKey } from '../../../providers/connection'
import { ActivityDataService } from '../../../services/activity-data.service'
import { ConnectionSettings } from '../../../services/connection-settings.service'
import { refusedAs } from '../../../services/failure'
import { ToastService } from '../../../services/toast.service'
import { confirmAction } from '../../confirm-dialog/confirm-dialog.component'
import type { SettingsProviderRow } from '../settings-dialog.types'
import type { SecretField, SingleField } from './source-draft-request'
import { SourceEditor } from './source-editor'
import { SourceHealthComponent } from './source-health/source-health.component'
import { RemovedSourceDraftComponent } from '../removed-source-draft/removed-source-draft.component'

/** A secret's tag: how it is stored, and whether that is as it should be. */
interface StoredTag {
  readonly text: string
  readonly tone: 'ok' | 'warn' | null
}

@Component({
  selector: 'app-settings-source-pane',
  imports: [
    SourceHealthComponent,
    ProviderFixActionComponent,
    RemovedSourceDraftComponent,
    AutoAnimateDirective,
    FeedbackComponent,
    IconButtonComponent,
    ButtonComponent,
    MatIconModule,
    FormField,
    FormRoot,
    MatFormFieldModule,
    MatInputModule,
    MatSlideToggleModule,
  ],
  templateUrl: './settings-source-pane.component.html',
  styleUrl: './settings-source-pane.component.scss',
})
export class SettingsSourcePaneComponent {
  private readonly data = inject(ActivityDataService)
  private readonly settings = inject(ConnectionSettings)
  private readonly destroyRef = inject(DestroyRef)
  private readonly dialog = inject(MatDialog)
  private readonly toast = inject(ToastService)

  readonly provider = input.required<SettingsProviderRow>()
  /** Emitted once the connection was removed, or its draft discarded after another program did. */
  readonly removed = output<void>()
  /** A connection to open instead: the source added again for a draft whose source was removed. */
  readonly opened = output<ConnectionKey>()

  private readonly key = computed(() => this.provider().key)
  protected readonly editor = new SourceEditor(this.key, () => void this.saveConfig())

  protected async recheck(): Promise<void> {
    const { key, info } = this.provider()
    await this.editor.operations.run(key, 'recheck', 'Checking the source again failed.', () =>
      this.data.recheckConnection(info.connection)
    )
  }

  protected fieldId(field: ProviderConfigFieldStateDto): string {
    return `${this.idPrefix()}-${field.key}`
  }

  protected labelFieldId(): string {
    return `${this.idPrefix()}-label`
  }

  private idPrefix(): string {
    const { source, name } = this.provider().info.connection
    return `provider-config-${source}-${name}`
  }

  /** What a field's label names: a switch's button, or the field's input. */
  protected controlId(field: ProviderConfigFieldStateDto): string {
    const id = this.fieldId(field)
    return field.shape === 'bool' ? `${id}-button` : id
  }

  /** A saved secret gets a replacement hint. Other fields can suggest an input. */
  protected placeholderFor(field: SingleField): string {
    if (this.editor.isSecretFieldSet(field)) return 'Saved; type to replace'
    return field.placeholder ?? ''
  }

  /** How a secret is stored, as its tag says it, and whether that is as it should be. */
  protected storedTag(field: SecretField): StoredTag {
    if (!this.editor.isSecretFieldSet(field) || field.stored === null) {
      return { text: 'Not set', tone: null }
    }
    switch (field.stored.kind) {
      case 'sealed':
        return field.stored.store === 'os'
          ? { text: 'Stored securely', tone: 'ok' }
          : { text: 'Stored in a key file', tone: 'ok' }
      case 'sealedForOtherServer':
        return { text: 'Saved for another server; enter it again', tone: 'warn' }
      case 'sealedWithOtherKey':
        return { text: 'Saved on another computer; enter it again', tone: 'warn' }
      case 'savedByNewerVersion':
        return { text: 'Saved by a newer Activity Log', tone: 'warn' }
      case 'unreadable':
        return { text: 'Cannot be read; enter it again', tone: 'warn' }
      case 'plainText':
        return { text: 'Stored as plain text', tone: 'warn' }
    }
  }

  protected inputTypeFor(field: SingleField): string {
    // Signal Forms parses a `null` model as a number in a text input, and a cleared secret is `null`.
    if (field.shape === 'secret') {
      return 'password'
    }

    switch (field.valueType) {
      case 'int':
        return 'number'
      case 'email':
        return 'email'
      case 'url':
        return 'url'
      default:
        return 'text'
    }
  }

  protected async removeConnection(): Promise<void> {
    const { recovery, drafts, operations } = this.editor
    const read = recovery.read()
    if (!read?.state || !this.editor.canRemove()) return
    const { key, revision: basedOn, state } = read
    const label = this.provider().info.label
    const confirmed = await confirmAction(this.dialog, {
      title: `Remove ${label}?`,
      message: 'Its settings are deleted from the config file. You can add it again later.',
      confirmLabel: 'Remove',
      tone: 'danger',
    })
    if (!confirmed || operations.isRunning(key, 'remove') || operations.isRunning(key, 'save'))
      return
    const revision = drafts.revisionOf(key)
    if (this.key() === key) recovery.invalidateCheck()
    const removed = await operations.run(key, 'remove', 'Failed to remove the source.', () =>
      this.settings.removeConnection({ ...state.connection, basedOn })
    )
    if (removed.kind === 'superseded') return
    if (removed.kind === 'failed') {
      if (!this.destroyRef.destroyed && refusedAs(removed.failure, 'conflict')) {
        recovery.begin(key, drafts.revisionOf(key))
      }
      return
    }

    this.toast.success(`${label} removed`)
    const standing = this.data.receiptStanding(removed.value.installed)
    const selected = !this.destroyRef.destroyed && this.key() === key
    if (standing === 'otherHost' || standing === 'notInstalled') {
      if (selected) recovery.reload()
      return
    }
    drafts.settled(key, revision)
    if (selected) this.removed.emit()
  }

  private async saveConfig(): Promise<void> {
    const { recovery, drafts, operations } = this.editor
    const request = this.editor.request()
    const draft = this.editor.draft()
    if (!request || !draft || !this.editor.canSave()) return
    const key = this.key()
    const label = request.label ?? this.provider().info.label
    const revision = drafts.set(key, draft)
    const readsAtSend = recovery.reads
    recovery.invalidateCheck()
    const saved = await operations.run(key, 'save', 'Failed to save provider settings.', () =>
      this.settings.saveProviderConfig(request)
    )
    if (saved.kind === 'superseded') return
    if (saved.kind === 'failed') {
      if (this.destroyRef.destroyed || drafts.revisionOf(key) !== revision) return
      const { failure } = saved
      // The desktop may lose the answer after writing. Only a read is safe to repeat.
      if (
        refusedAs(failure, 'conflict') ||
        refusedAs(failure, 'internal') ||
        refusedAs(failure, 'unreachable') ||
        failure.kind === 'other'
      ) {
        recovery.begin(key, revision)
      }
      return
    }

    drafts.settled(key, revision)
    this.toast.success(`${label} saved`)
    if (this.destroyRef.destroyed || this.key() !== key) return
    if (
      this.data.receiptStanding(saved.value.installed) === 'current' &&
      recovery.reads === readsAtSend
    ) {
      recovery.install(key, saved.value.snapshot)
    } else {
      recovery.reload()
    }
  }
}
