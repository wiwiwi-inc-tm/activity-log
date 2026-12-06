/// <reference types="@vitest/browser-playwright" />
// The health card in a real browser (`ng test --configuration layout`, Chromium): "Check again"
// sits in the middle of a tall card, beside its title, reason and fix action, at every width the
// settings pane has, which only a layout engine can tell.
import { render } from '@testing-library/angular'
import { describe, expect, it } from 'vitest'
import { page } from 'vitest/browser'
import type { ProviderInfo } from '../../../../generated/activity'
import { waitForLayout } from '../../../../testing/layout'
import { SourceHealthComponent } from './source-health.component'

const REFUSED_JIRA: ProviderInfo = {
  connection: { source: 'jira', name: 'work' },
  label: 'Work',
  status: 'unavailable',
  usable: false,
  supportedOs: ['windows', 'macos', 'linux'],
  reason: 'Jira credentials invalid',
  problem: 'refused',
  recheckable: true,
  fixAction: {
    kind: 'web',
    action: {
      kind: 'createToken',
      url: 'https://jira.example.org/secure/ViewProfile.jspa?selectedTab=com.atlassian.pats.pats-plugin:jira-user-personal-access-tokens',
      instructions:
        'Open your Jira Data Center profile, select Personal access tokens, and choose Create token. The token uses your account permissions.',
    },
  },
  checkedAt: '2026-12-06T16:31:00Z',
}

/** How far the button's middle is from the card's, in pixels. */
async function offCentre(width: number): Promise<number> {
  await page.viewport(width, 800)
  const { container } = await render(
    `<div style="max-width: 720px; padding: 16px"><app-source-health [info]="info" /></div>`,
    { imports: [SourceHealthComponent], componentProperties: { info: REFUSED_JIRA } }
  )
  await waitForLayout()
  const card = container.querySelector('.health')
  const button = container.querySelector('.health-action')
  if (!card || !button) throw new Error('the card shows Check again')
  const cardBox = card.getBoundingClientRect()
  const buttonBox = button.getBoundingClientRect()
  // The card is tall, so a button at its top would be far from its middle.
  expect(cardBox.height).toBeGreaterThan(buttonBox.height * 2)
  return Math.abs(buttonBox.top + buttonBox.height / 2 - (cardBox.top + cardBox.height / 2))
}

describe('the source health card in a browser', () => {
  it('centres Check again in a tall card beside the settings dialog’s pane', async () => {
    expect(await offCentre(1280)).toBeLessThanOrEqual(1)
  })

  it('centres Check again on a phone', async () => {
    expect(await offCentre(390)).toBeLessThanOrEqual(1)
  })
})
