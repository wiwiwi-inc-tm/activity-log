/// <reference types="@vitest/browser-playwright" />
// The Updates card in a real browser (`ng test --configuration layout`, Chromium), on a phone
// with a touch screen, where it is the one place for the update: every action gives a finger
// 44 px. Only a layout engine can tell.
import { afterEach, describe, expect, it } from 'vitest'
import { cdp, page } from 'vitest/browser'
import type { UpdateState } from '../../../../generated/activity'
import {
  MockBackendTransport,
  updateInfoOf,
  updateOffer,
} from '../../../../testing/activity-fixtures'
import { openApp } from '../../../../testing/app'
import { waitForLayout } from '../../../../testing/layout'

/** The least a finger is given where the pointer cannot hover, Apple's 44 pt. */
const TOUCH_TARGET = 44

/** A touch screen: the pointer cannot hover (`ui.no-hover`). */
async function touch(enabled: boolean): Promise<void> {
  await cdp().send('Emulation.setTouchEmulationEnabled', { enabled, maxTouchPoints: 5 })
}

describe('the Updates card in a browser', () => {
  afterEach(() => touch(false))

  it.each<[string, UpdateState]>([
    ['Download…', { state: 'available', offer: updateOffer }],
    ['Install and restart…', { state: 'ready', offer: updateOffer }],
  ])('gives a finger 44 px for Check for updates and %s on a phone', async (step, state) => {
    await page.viewport(390, 844)
    await touch(true)
    const backend = new MockBackendTransport()
    backend.updateInfo = updateInfoOf(state)
    await openApp('/timeline?settings=general', { backend })
    await expect
      .poll(() => document.querySelectorAll('app-settings-update-card button').length, {
        timeout: 10_000,
      })
      .toBe(2)
    await waitForLayout()

    const buttons = [...document.querySelectorAll<HTMLElement>('app-settings-update-card button')]
    expect(buttons.map(button => button.textContent?.trim())).toEqual(['Check for updates', step])
    for (const button of buttons) {
      expect(button.getBoundingClientRect().height).toBeGreaterThanOrEqual(TOUCH_TARGET)
    }
  })
})
