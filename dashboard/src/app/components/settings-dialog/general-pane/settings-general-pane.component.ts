import { Component, inject } from '@angular/core'
import notices from '../../../../assets/third-party/related.txt'
import { RuntimeEnvironmentService } from '../../../services/backend/runtime-environment.service'
import { SettingsKeyboardCardComponent } from './keyboard-card/settings-keyboard-card.component'
import { SettingsThemeCardComponent } from './theme-card/settings-theme-card.component'
@Component({
  selector: 'app-settings-general-pane',
  imports: [SettingsKeyboardCardComponent, SettingsThemeCardComponent],
  templateUrl: './settings-general-pane.component.html',
  styleUrl: './settings-general-pane.component.scss',
})
export class SettingsGeneralPaneComponent {
  protected readonly searchNotices = inject(RuntimeEnvironmentService).isTauri() ? notices : null
}
