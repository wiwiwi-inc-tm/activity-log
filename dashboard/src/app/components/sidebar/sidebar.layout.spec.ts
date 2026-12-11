/// <reference types="@vitest/browser-playwright" />
// The sidebar's foot in a real browser (`ng test --configuration layout`, Chromium): the update
// on offer sits at the end of the help's row on wide screens and between the help and Settings
// in the rail, nothing over anything else and nothing cut by the sidebar. Only a layout engine
// can tell.
import { afterEach, describe, expect, it } from 'vitest'
import { cdp, page, userEvent } from 'vitest/browser'
import { MockBackendTransport, updateInfoOf, updateOffer } from '../../testing/activity-fixtures'
import { openApp } from '../../testing/app'
import { waitForLayout } from '../../testing/layout'

/** A touch screen: the pointer cannot hover (`ui.no-hover`). */
async function touch(enabled: boolean): Promise<void> {
  await cdp().send('Emulation.setTouchEmulationEnabled', { enabled, maxTouchPoints: 5 })
}

/** The opacity Material's state layer shows the update button with now, its hover look. */
function stateLayer(): string {
  const layer = document.querySelector('.update-button .mat-mdc-button-persistent-ripple')
  if (!layer) throw new Error('the update button has its state layer')
  return getComputedStyle(layer, '::before').opacity
}

/** A desktop window, and one narrow enough for the rail (at or below a tablet's 900 px). */
const DESKTOP = { width: 1280, height: 800 }
const RAIL = { width: 860, height: 700 }

async function openWithUpdate(
  size: { width: number; height: number },
  os: 'mac' | 'other' = 'mac'
): Promise<void> {
  await page.viewport(size.width, size.height)
  const backend = new MockBackendTransport()
  backend.updateInfo = updateInfoOf({
    state: 'available',
    offer: updateOffer,
    checkedAt: '2026-12-11T09:00:00Z',
  })
  await openApp('/timeline', { backend, platform: { os, build: 'browser' } })
  await expect.poll(() => document.querySelector('.update-button')).not.toBeNull()
  await waitForLayout()
}

function box(selector: string): DOMRect {
  const element = document.querySelector(selector)
  if (!element) throw new Error(`the sidebar has ${selector}`)
  return element.getBoundingClientRect()
}

function overlaps(a: DOMRect, b: DOMRect): boolean {
  return a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/** Whether `inner` lies within `outer`, within a pixel's rounding. */
function within(inner: DOMRect, outer: DOMRect): boolean {
  return (
    inner.left >= outer.left - 1 &&
    inner.right <= outer.right + 1 &&
    inner.top >= outer.top - 1 &&
    inner.bottom <= outer.bottom + 1
  )
}

describe('the sidebar’s update in a browser', () => {
  afterEach(async () => {
    await touch(false)
    document.documentElement.classList.remove('touch-input')
    localStorage.clear()
  })

  it('sits at the end of the help’s row on a desktop, beside it and inside the sidebar', async () => {
    await openWithUpdate(DESKTOP)
    const sidebar = box('.sidebar')
    const help = box('.help-button')
    const update = box('.update-button')
    const settings = box('.settings-button')

    expect(update.width).toBeGreaterThanOrEqual(36)
    expect(
      Math.abs(update.top + update.height / 2 - (help.top + help.height / 2))
    ).toBeLessThanOrEqual(1)
    expect(update.left).toBeGreaterThanOrEqual(help.right)
    expect(overlaps(update, help)).toBe(false)
    expect(overlaps(update, settings)).toBe(false)
    expect(within(update, sidebar)).toBe(true)
    // The help keeps room for its label beside the icon.
    const label = box('.help-label')
    expect(label.width).toBeGreaterThan(60)
    expect(settings.top).toBeGreaterThanOrEqual(help.bottom)
  })

  it.each(['mac', 'other'] as const)(
    'leaves the help’s label clear of its resting Shift tag beside the update (%s)',
    async os => {
      await openWithUpdate(DESKTOP, os)
      const label = document.querySelector('.help-label')
      const tag = document.querySelector('.help-button app-key-tag')
      if (!label?.firstChild || !tag) throw new Error('the help has its label and its tag')
      expect(getComputedStyle(tag).visibility).toBe('visible')
      // Where the label's text ends on screen: its own end, or where its ellipsis cuts it.
      const range = document.createRange()
      range.selectNodeContents(label)
      const textEnd = Math.min(
        range.getBoundingClientRect().right,
        label.getBoundingClientRect().right
      )

      expect(textEnd).toBeLessThanOrEqual(tag.getBoundingClientRect().left)
    }
  )

  it('gives a finger 44 px on a touch screen, the row laid out as with a mouse', async () => {
    await openWithUpdate(DESKTOP)
    const withMouse = box('.update-button')
    await touch(true)
    await waitForLayout()

    const target = box('.update-button .mat-mdc-button-touch-target')
    const button = box('.update-button')
    expect(target.width).toBeGreaterThanOrEqual(44)
    expect(target.height).toBeGreaterThanOrEqual(44)
    expect(button.toJSON()).toEqual(withMouse.toJSON())
    // Where the target reaches, a tap lands on the update.
    const hit = document.elementFromPoint(target.left + 1, target.top + target.height / 2)
    expect(document.querySelector('.update-button')?.contains(hit)).toBe(true)
  })

  it('keeps no hover look after a touch, on a touch screen or a device with both', async () => {
    await openWithUpdate(DESKTOP)
    const button = document.querySelector<HTMLElement>('.update-button')
    if (!button) throw new Error('the update shows')
    // With a mouse, the state layer shows under the pointer.
    await userEvent.hover(button)
    await expect.poll(stateLayer).not.toBe('0')

    // A device with a mouse whose last input was a touch (`utils/touch-input.ts`).
    document.documentElement.classList.add('touch-input')
    await expect.poll(stateLayer).toBe('0')
    document.documentElement.classList.remove('touch-input')

    await touch(true)
    await expect.poll(stateLayer).toBe('0')
  })

  it('shows the help’s whole label on a touch screen, where no Shift tag shows', async () => {
    await openWithUpdate(DESKTOP)
    await touch(true)
    await waitForLayout()

    const label = document.querySelector<HTMLElement>('.help-label')
    if (!label) throw new Error('the help has its label')
    expect(label.scrollWidth).toBeLessThanOrEqual(label.clientWidth)
  })

  it('is an icon row between the help and Settings in the rail, inside the rail', async () => {
    await openWithUpdate(RAIL)
    expect(document.querySelector('.sidebar')?.classList.contains('is-rail')).toBe(true)
    const rail = box('.sidebar')
    const help = box('.help-button')
    const update = box('.update-button')
    const settings = box('.settings-button')

    expect(update.top).toBeGreaterThanOrEqual(help.bottom)
    expect(settings.top).toBeGreaterThanOrEqual(update.bottom)
    const centre = (rect: DOMRect): number => rect.left + rect.width / 2
    expect(Math.abs(centre(update) - centre(help))).toBeLessThanOrEqual(1)
    expect(update.height).toBeGreaterThanOrEqual(44)
    for (const other of [help, settings]) expect(overlaps(update, other)).toBe(false)
    expect(within(update, rail)).toBe(true)
  })
})
