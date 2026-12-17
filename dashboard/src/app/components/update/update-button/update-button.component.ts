import { Component, computed, inject, input } from '@angular/core'
import { MatIconButton } from '@angular/material/button'
import { MatIconModule } from '@angular/material/icon'
import { MatProgressSpinnerModule } from '@angular/material/progress-spinner'
import { MatTooltipModule } from '@angular/material/tooltip'
import { AppUpdateService } from '../../../services/app-update.service'
import { updateButtonText, updateStatusText, updateStepLabel } from '../update-text'

@Component({
  selector: 'app-update-button',
  host: { '[class.settings-footer]': 'settings() && info()' },
  imports: [MatIconButton, MatIconModule, MatProgressSpinnerModule, MatTooltipModule],
  templateUrl: './update-button.component.html',
  styleUrl: './update-button.component.scss',
})
export class UpdateButtonComponent {
  readonly settings = input(false)
  private readonly updates = inject(AppUpdateService)
  protected readonly info = this.updates.info
  protected readonly step = this.updates.step
  protected readonly working = this.updates.working
  protected readonly percent = this.updates.percent
  protected readonly refusal = this.updates.checkRefusal
  protected readonly status = updateStatusText
  protected readonly check = computed(
    () => this.settings() && !this.step() && this.updates.canCheck()
  )
  protected readonly tooltip = computed(() => {
    const info = this.info()
    if (!info) return null
    const error = this.refusal()?.message
    const text = updateButtonText(info.state)
    if (!this.settings() && !text && !error) return null
    const detail = text ?? (error ? null : updateStatusText(info.state))
    return [detail, error, `Installed version: ${info.installed}`].filter(Boolean).join('\n')
  })

  protected readonly label = computed(() => {
    if (this.check()) return 'Check for updates'
    const step = this.step()
    return step ? updateStepLabel(step) : this.tooltip()
  })

  protected run(): void {
    const step = this.step()
    if (step) void this.updates.take(step)
    else if (this.check()) void this.updates.check()
  }
}
