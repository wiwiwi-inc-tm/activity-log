import { Component, computed, inject, input } from '@angular/core'
import { MatIconButton } from '@angular/material/button'
import { MatIconModule } from '@angular/material/icon'
import { MatProgressSpinnerModule } from '@angular/material/progress-spinner'
import { MatTooltipModule } from '@angular/material/tooltip'
import { AppUpdateService } from '../../../services/app-update.service'
import { updateButtonText } from '../update-text'

/**
 * The sidebar's update button, shown while an update is on offer. A click asks the desktop app to
 * install it, which asks the user in its native dialog first, or opens the release page where
 * this copy cannot update itself. While the update downloads it shows how far, and while it runs
 * it is disabled but interactive (`disabledInteractive`), so its tooltip still shows.
 */
@Component({
  selector: 'app-update-button',
  imports: [MatIconButton, MatIconModule, MatProgressSpinnerModule, MatTooltipModule],
  templateUrl: './update-button.component.html',
  styleUrl: './update-button.component.scss',
})
export class UpdateButtonComponent {
  /** The rail's square row; beside the help on wide screens it is a row's height. */
  readonly rail = input(false)

  private readonly updates = inject(AppUpdateService)
  protected readonly offer = this.updates.offer
  protected readonly busy = this.updates.busy
  protected readonly text = computed(() => {
    const info = this.updates.info()
    return info === null ? null : updateButtonText(info.state)
  })
  protected readonly working = this.updates.working
  protected readonly percent = this.updates.percent

  protected run(): void {
    const offer = this.offer()
    if (offer !== null && !this.busy()) void this.updates.update(offer)
  }
}
