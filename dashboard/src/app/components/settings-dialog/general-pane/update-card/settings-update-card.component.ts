import { Component, computed, inject } from '@angular/core'
import { MatProgressBarModule } from '@angular/material/progress-bar'
import { AppUpdateService } from '../../../../services/app-update.service'
import { ButtonComponent } from '../../../button/button.component'
import { UPDATE_AND_RESTART, updateStatusText } from '../../../update/update-text'

/**
 * The desktop app's version and its updates, and on a phone, which has no sidebar, the one place
 * for them: where they stand, the update on offer with the same native dialog the sidebar's
 * button opens, and a check now. Shown only where the desktop app says anything about updates.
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
  protected readonly offer = this.updates.offer
  protected readonly busy = this.updates.busy
  protected readonly refusal = this.updates.checkRefusal
  protected readonly updateAndRestart = `${UPDATE_AND_RESTART}…`
  protected readonly status = computed(() => {
    const info = this.info()
    return info === null ? null : updateStatusText(info.state)
  })
  protected readonly working = this.updates.working
  protected readonly percent = this.updates.percent
  protected readonly off = computed(() => this.info()?.state.state === 'off')

  protected check(): void {
    void this.updates.check()
  }

  protected update(): void {
    const offer = this.offer()
    if (offer !== null) void this.updates.update(offer)
  }
}
