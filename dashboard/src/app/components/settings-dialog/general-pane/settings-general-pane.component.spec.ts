import { render, screen } from '@testing-library/angular'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'
import { RuntimeEnvironmentService } from '../../../services/backend/runtime-environment.service'
import { SettingsGeneralPaneComponent } from './settings-general-pane.component'

describe('General settings', () => {
  it.each([true, false])(
    'shows the bundled search notices only on desktop (desktop %s)',
    async desktop => {
      await render(SettingsGeneralPaneComponent, {
        providers: [
          { provide: RuntimeEnvironmentService, useValue: { isTauri: (): boolean => desktop } },
        ],
      })
      const label = 'Search model and licenses'
      if (!desktop) {
        expect(screen.queryByText(label)).toBeNull()
        return
      }
      const details = screen.getByText(label).closest('details')
      expect(details?.open).toBe(false)
      await userEvent.click(screen.getByText(label))
      expect(details?.open).toBe(true)
      expect(details?.textContent).toMatch(/univo/i)
      expect(details?.textContent).toContain('Apache License')
      expect(details?.textContent).toContain('model2vec-rs')
    }
  )
})
