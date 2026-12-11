import { Component, inject } from '@angular/core'
import { AppUpdateService } from '../../../services/app-update.service'
import { SettingsKeyboardCardComponent } from './keyboard-card/settings-keyboard-card.component'
import { SettingsThemeCardComponent } from './theme-card/settings-theme-card.component'
import { SettingsUpdateCardComponent } from './update-card/settings-update-card.component'

/**
 * Settings › General: the theme, the desktop app's updates, and the keyboard. The theme and the
 * keyboard apply at once and are kept on the device.
 */
@Component({
  selector: 'app-settings-general-pane',
  imports: [SettingsKeyboardCardComponent, SettingsThemeCardComponent, SettingsUpdateCardComponent],
  templateUrl: './settings-general-pane.component.html',
  styleUrl: './settings-general-pane.component.scss',
})
export class SettingsGeneralPaneComponent {
  protected readonly updates = inject(AppUpdateService).info
}
