import { render, screen } from '@testing-library/angular'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { ActivityBackendClient } from '../../../services/backend/backend-client'
import { RuntimeEnvironmentService } from '../../../services/backend/runtime-environment.service'
import { SettingsGeneralPaneComponent } from './settings-general-pane.component'

describe('General settings', () => {
  it.each([true, false])(
    'shows the bundled search notices only on desktop (desktop %s)',
    async desktop => {
      const check = vi.fn().mockResolvedValue(false)
      const change = vi.fn().mockResolvedValueOnce(true).mockResolvedValueOnce(false)
      await render(SettingsGeneralPaneComponent, {
        providers: [
          {
            provide: ActivityBackendClient,
            useValue: { smartSuggestionsEnabled: check, setSmartSuggestions: change },
          },
          { provide: RuntimeEnvironmentService, useValue: { isTauri: (): boolean => desktop } },
        ],
      })
      const label = 'Search model and licenses'
      if (!desktop) {
        expect(screen.queryByText(label)).toBeNull()
        expect(screen.queryByText('Smart suggestions')).toBeNull()
        expect(check).not.toHaveBeenCalled()
        return
      }
      expect(change).not.toHaveBeenCalled()
      await userEvent.click(await screen.findByRole('button', { name: 'Download and enable' }))
      expect(change).toHaveBeenCalledWith(true)
      await userEvent.click(
        await screen.findByRole('button', { name: 'Turn off and remove model' })
      )
      expect(change).toHaveBeenLastCalledWith(false)
      expect(await screen.findByRole('button', { name: 'Download and enable' })).toBeTruthy()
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
