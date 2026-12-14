import { Component, computed, inject } from '@angular/core'
import { MatProgressBarModule } from '@angular/material/progress-bar'
import { AppUpdateService } from '../../../../services/app-update.service'
import { ButtonComponent } from '../../../button/button.component'
import { updateStatusText, updateStepLabel } from '../../../update/update-text'

/**
 * The desktop app's version and its updates, and on a phone, which has no sidebar, the one place
 * for them: where they stand, what can be done with the update now (the same steps and dialogs as
 * the sidebar's button), and a check now. Shown only where the desktop app says anything about
 * updates.
 */
@Component({
  selector: 'app-settings-update-card',
  imports: [ButtonComponent, MatProgressBarModule],
  templateUrl: './settings-update-card.component.html',
  styleUrl: './settings-update-card.component.scss',
})
export class SettingsUpdateCardComponent {
  private readonly updates = inject(AppUpdateService)
  protected readonly info = this.updates.info
  protected readonly step = this.updates.step
  protected readonly uncertain = this.updates.installUncertain
  protected readonly canCheck = this.updates.canCheck
  protected readonly refusal = this.updates.checkRefusal
  protected readonly stepLabel = updateStepLabel
  protected readonly status = computed(() => {
    const info = this.info()
    return info === null ? null : updateStatusText(info.state)
  })
  protected readonly working = this.updates.working
  protected readonly percent = this.updates.percent

  protected check(): void {
    void this.updates.check()
  }

  protected take(): void {
    const step = this.step()
    if (step !== null) void this.updates.take(step)
  }
}
