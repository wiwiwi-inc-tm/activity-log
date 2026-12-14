import { Component, computed, inject, input } from '@angular/core'
import { MatIconButton } from '@angular/material/button'
import { MatIconModule } from '@angular/material/icon'
import { MatProgressSpinnerModule } from '@angular/material/progress-spinner'
import { MatTooltipModule } from '@angular/material/tooltip'
import { AppUpdateService } from '../../../services/app-update.service'
import { updateButtonText } from '../update-text'

/**
 * The sidebar's update button, shown for an offer or an uncertain install. Available, a click shows the
 * notes, where Download starts the download; downloaded, it becomes Install, which asks before it
 * restarts the app. While the update downloads it shows how far, and while nothing can be done it
 * is disabled but interactive (`disabledInteractive`), so its tooltip still shows.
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
  protected readonly step = this.updates.step
  protected readonly text = computed(() => {
    const info = this.updates.info()
    return info === null ? null : updateButtonText(info.state)
  })
  protected readonly uncertain = this.updates.installUncertain
  protected readonly working = this.updates.working
  protected readonly percent = this.updates.percent

  protected run(): void {
    const step = this.step()
    if (step !== null) void this.updates.take(step)
  }
}
