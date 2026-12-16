/// <reference types="@vitest/browser-playwright" />
// The Settings footer in a real browser (`ng test --configuration layout`, Chromium), on a phone
// with a touch screen, where it is the one place for the update: every action gives a finger
// 44 px. Only a layout engine can tell.
import { afterEach, describe, expect, it } from 'vitest'
import { cdp, page } from 'vitest/browser'
import type { UpdateState } from '../../../generated/activity'
import { MockBackendTransport, updateInfoOf, updateOffer } from '../../../testing/activity-fixtures'
import { openApp } from '../../../testing/app'
import { waitForLayout } from '../../../testing/layout'

/** The least a finger is given where the pointer cannot hover, Apple's 44 pt. */
const TOUCH_TARGET = 44

/** A touch screen: the pointer cannot hover (`ui.no-hover`). */
async function touch(enabled: boolean): Promise<void> {
  await cdp().send('Emulation.setTouchEmulationEnabled', { enabled, maxTouchPoints: 5 })
}

describe('the Settings footer in a browser', () => {
  afterEach(() => touch(false))

  it.each([390, 900, 1280])(
    'keeps the installed version and action still after an error at %i px',
    async width => {
      await page.viewport(width, 640)
      const backend = new MockBackendTransport()
      backend.updateInfo = updateInfoOf({ state: 'idle', checkedAt: '2026-12-13T09:00:00Z' })
      await openApp(width === 390 ? '/timeline?settings=home' : '/timeline?settings=general', {
        backend,
      })
      const positions = () =>
        ['.update-label', 'button'].map(
          selector =>
            document
              .querySelector('app-settings-nav app-update-button ' + selector)
              ?.getBoundingClientRect().top
        )
      await expect.poll(() => positions()[0]).toBeDefined()
      await waitForLayout()
      const before = positions()
      backend.pushUpdate(updateInfoOf({ state: 'failed', failure: 'offline', offer: null }, 2))
      await expect
        .poll(() => document.querySelector('app-settings-nav [aria-live]')?.textContent)
        .toContain("couldn't reach GitHub")
      await waitForLayout()
      expect(positions()).toEqual(before)
      expect(
        document.querySelector('app-settings-nav [aria-live]')?.getBoundingClientRect().height
      ).toBeLessThanOrEqual(1)
    }
  )

  it.each<[string, UpdateState]>([
    ['Check for updates', { state: 'idle', checkedAt: null }],
    ['Download…', { state: 'available', offer: updateOffer }],
    ['Install and restart…', { state: 'ready', offer: updateOffer }],
  ])('gives a finger 44 px for only %s on a phone', async (step, state) => {
    await page.viewport(390, 844)
    await touch(true)
    const backend = new MockBackendTransport()
    backend.updateInfo = updateInfoOf(state)
    await openApp('/timeline?settings=home', { backend })
    await expect
      .poll(() => document.querySelectorAll('app-settings-nav app-update-button button').length, {
        timeout: 10_000,
      })
      .toBe(1)
    await waitForLayout()

    const buttons = [
      ...document.querySelectorAll<HTMLElement>('app-settings-nav app-update-button button'),
    ]
    expect(buttons.map(button => button.getAttribute('aria-label'))).toEqual([step])
    for (const button of buttons) {
      expect(button.getBoundingClientRect().height).toBeGreaterThanOrEqual(TOUCH_TARGET)
    }
  })
})
