/// <reference types="@vitest/browser-playwright" />
// The release notes dialog in a real browser (`ng test --configuration layout`, Chromium), at a
// phone's width: long notes scroll inside the dialog while its title and its actions stay in
// view, and nothing is cut by the screen. Only a layout engine can tell.
import { TestBed } from '@angular/core/testing'
import { MatDialog } from '@angular/material/dialog'
import { describe, expect, it } from 'vitest'
import { page } from 'vitest/browser'
import { updateOffer } from '../../../testing/activity-fixtures'
import { openApp } from '../../../testing/app'
import { waitForLayout } from '../../../testing/layout'
import { openReleaseNotes } from './release-notes-dialog.component'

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
})
