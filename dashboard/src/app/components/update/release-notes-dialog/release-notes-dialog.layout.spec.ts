/// <reference types="@vitest/browser-playwright" />
// The release notes dialog in a real browser (`ng test --configuration layout`, Chromium), at a
// phone's width: long notes scroll inside the dialog while its title and its actions stay in
// view, and nothing is cut by the screen. Only a layout engine can tell.
import { TestBed } from '@angular/core/testing'
import { MatDialog } from '@angular/material/dialog'
import { afterEach, describe, expect, it } from 'vitest'
import { cdp, page } from 'vitest/browser'
import { confirmAction } from '../../confirm-dialog/confirm-dialog.component'
import { updateOffer } from '../../../testing/activity-fixtures'
import { openApp } from '../../../testing/app'
import { waitForLayout } from '../../../testing/layout'
import { installConfirmation } from '../update-text'
import { openReleaseNotes } from './release-notes-dialog.component'

/** The least a finger is given where the pointer cannot hover, Apple's 44 pt. */
const TOUCH_TARGET = 44

/** A touch screen: the pointer cannot hover (`ui.no-hover`). */
async function touch(enabled: boolean): Promise<void> {
  await cdp().send('Emulation.setTouchEmulationEnabled', { enabled, maxTouchPoints: 5 })
}

/** Turns the mouse wheel over the middle of `element`, as a person scrolls it. */
async function wheel(element: HTMLElement, deltaY: number): Promise<void> {
  const rect = element.getBoundingClientRect()
  await cdp().send('Input.dispatchMouseEvent', {
    type: 'mouseWheel',
    x: rect.left + rect.width / 2,
    y: rect.top + rect.height / 2,
    deltaX: 0,
    deltaY,
  })
}

/** The heights of the buttons in `selector`, by their labels. */
function buttonHeights(selector: string): Record<string, number> {
  return Object.fromEntries(
    [...document.querySelectorAll<HTMLElement>(`${selector} button`)].map(button => [
      button.textContent?.trim() ?? '',
      button.getBoundingClientRect().height,
    ])
  )
}

/** A changelog much longer than a phone's screen, with a line no word break helps. */
const LONG_NOTES = [
  '### Features',
  ...Array.from(
    { length: 60 },
    (_, i) => `- Change number ${i + 1}, described in a full sentence.`
  ),
  `- ${'https://example.com/a/very/long/link/'.repeat(6)}`,
].join('\n')

function box(selector: string): DOMRect {
  const element = document.querySelector(selector)
  if (!element) throw new Error(`the dialog has ${selector}`)
  return element.getBoundingClientRect()
}

describe('the release notes dialog in a browser', () => {
  afterEach(() => touch(false))

  it('scrolls long notes inside itself at a phone’s width, its actions in view', async () => {
    await page.viewport(390, 844)
    await openApp('/timeline')
    void openReleaseNotes(TestBed.inject(MatDialog), { ...updateOffer, notes: LONG_NOTES })
    await expect.poll(() => document.querySelector('.notes-actions')).not.toBeNull()
    await waitForLayout()

    const screen = { width: window.innerWidth, height: window.innerHeight }
    const card = box('.notes')
    const title = box('.notes-title')
    const content = box('.notes-content')
    const actions = box('.notes-actions')
    for (const part of [card, title, content, actions]) {
      expect(part.left).toBeGreaterThanOrEqual(0)
      expect(part.right).toBeLessThanOrEqual(screen.width)
      expect(part.top).toBeGreaterThanOrEqual(0)
      expect(part.bottom).toBeLessThanOrEqual(screen.height)
    }
    expect(content.top).toBeGreaterThanOrEqual(title.bottom)
    expect(actions.top).toBeGreaterThanOrEqual(content.bottom)

    const scroller = document.querySelector<HTMLElement>('.notes-content')
    if (!scroller) throw new Error('the dialog has its notes')
    expect(scroller.scrollHeight).toBeGreaterThan(scroller.clientHeight)
    // The wheel scrolls the notes themselves, as a person would.
    expect(scroller.scrollTop).toBe(0)
    await wheel(scroller, 400)
    await expect.poll(() => scroller.scrollTop).toBeGreaterThan(0)
    expect(box('.notes-actions').toJSON()).toEqual(actions.toJSON())
    // Nothing runs off sideways: the long link wraps.
    expect(scroller.scrollWidth).toBeLessThanOrEqual(scroller.clientWidth)

    for (const name of ['Not now', 'Download']) {
      const button = [...document.querySelectorAll<HTMLElement>('.notes-actions button')].find(
        element => element.textContent?.trim() === name
      )
      if (!button) throw new Error(`the dialog has ${name}`)
      const rect = button.getBoundingClientRect()
      const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2)
      expect(button.contains(hit)).toBe(true)
    }
  })

  it('gives a finger 44 px for its actions and the install confirm’s on a touch screen', async () => {
    await page.viewport(390, 844)
    await touch(true)
    await openApp('/timeline')
    const dialogs = TestBed.inject(MatDialog)

    void openReleaseNotes(dialogs, { ...updateOffer, notes: 'Fixed the week view.' })
    await expect.poll(() => document.querySelector('.notes-actions')).not.toBeNull()
    await waitForLayout()
    const notes = buttonHeights('.notes-actions')
    dialogs.closeAll()
    await expect.poll(() => document.querySelector('.notes-actions')).toBeNull()

    void confirmAction(dialogs, installConfirmation(updateOffer))
    await expect.poll(() => document.querySelector('.confirm-actions')).not.toBeNull()
    await waitForLayout()
    const confirm = buttonHeights('.confirm-actions')

    expect(Object.keys(notes)).toEqual(['Not now', 'Download'])
    expect(Object.keys(confirm)).toEqual(['Cancel', 'Update and restart'])
    for (const height of [...Object.values(notes), ...Object.values(confirm)]) {
      expect(height).toBeGreaterThanOrEqual(TOUCH_TARGET)
    }
  })
})
