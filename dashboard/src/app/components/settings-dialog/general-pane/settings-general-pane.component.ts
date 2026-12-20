import { Component, inject } from '@angular/core'
import notices from '../../../../assets/third-party/related.txt'
import { RuntimeEnvironmentService } from '../../../services/backend/runtime-environment.service'
import { SmartSuggestions } from '../../../services/smart-suggestions.service'
import { ButtonComponent } from '../../button/button.component'
import { SettingsKeyboardCardComponent } from './keyboard-card/settings-keyboard-card.component'
import { SettingsThemeCardComponent } from './theme-card/settings-theme-card.component'
@Component({
  selector: 'app-settings-general-pane',
  imports: [ButtonComponent, SettingsKeyboardCardComponent, SettingsThemeCardComponent],
  templateUrl: './settings-general-pane.component.html',
  styleUrl: './settings-general-pane.component.scss',
})
export class SettingsGeneralPaneComponent {
  protected readonly suggestions = inject(SmartSuggestions)
  protected readonly searchNotices = inject(RuntimeEnvironmentService).isTauri() ? notices : null
}
