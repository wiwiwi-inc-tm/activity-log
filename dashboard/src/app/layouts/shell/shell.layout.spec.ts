/// <reference types="@vitest/browser-playwright" />
// The shell in a real browser (`ng test --configuration layout`, Chromium): what only a layout
// engine can tell, such as controls that overlap, text sizes a touch screen gets, a notice that
// covers a card, a slide that runs. Sizes are the phones' and windows' that broke before.
import { Component } from '@angular/core'
import { TestBed } from '@angular/core/testing'
import { MatFormFieldModule } from '@angular/material/form-field'
import { MatInputModule } from '@angular/material/input'
import { afterEach, describe, expect, it } from 'vitest'
import { cdp, page, userEvent } from 'vitest/browser'
import { failure } from '../../services/failure'
import { NoticeService } from '../../services/notice.service'
import { activityLog, incompleteLog, MockBackendTransport } from '../../testing/activity-fixtures'
import { openApp } from '../../testing/app'
import { localDayRange } from '../../utils/local-day'

const RANGE = 'from=2026-05-17&to=2026-05-18'

/** A field as the settings draw theirs. */
@Component({
  imports: [MatFormFieldModule, MatInputModule],
  template: `<mat-form-field appearance="outline"
    ><input matInput aria-label="Probe"
  /></mat-form-field>`,
})
class MaterialField {}

/** A touch screen: the pointer cannot hover (`ui.no-hover`, `ui.field-text`). */
async function touch(enabled: boolean): Promise<void> {
  await cdp().send('Emulation.setTouchEmulationEnabled', { enabled, maxTouchPoints: 5 })
}

/** The screen's safe area at the sides, as a phone on its side has it (`env()` is 0 here). */
function sideInsets(px: number): () => void {
  const style = document.createElement('style')
  style.textContent = `app-shell-layout { padding-inline: ${px}px !important; }`
  document.head.append(style)
  return () => style.remove()
}

/** Two frames: what a change lays out and what observes it has run. */
async function frames(): Promise<void> {
  for (let i = 0; i < 2; i++) await new Promise(resolve => requestAnimationFrame(resolve))
}

function noticeBounds(): DOMRect | undefined {
  return document.querySelector('.mat-mdc-snack-bar-container')?.getBoundingClientRect()
}

interface Box {
  readonly name: string
  readonly rect: DOMRect
}

/** The header's controls on screen: hidden ones (`display: none`, visually hidden) are left out. */
function headerControls(): Box[] {
  const header = document.querySelector('app-header')
  if (!header) throw new Error('the header is on screen')
  const named: [string, string][] = [
    ['.brand-mark', 'brand'],
    ['.brand-title', 'brand title'],
    ['.range-label', 'range label'],
    ['.range-input', 'date'],
    ['.range-toggle', 'calendar'],
    ['.range-sep', 'arrow'],
    ['.btn-collect', 'Collect'],
    ['.btn-refresh', 'Refresh'],
    ['.header-actions button', 'action'],
  ]
  return named
    .flatMap(([selector, name]) =>
      [...header.querySelectorAll(selector)].map((element, index) => ({
        name: `${name} ${index + 1}`,
        rect: element.getBoundingClientRect(),
      }))
    )
    .filter(({ rect }) => rect.width > 1 && rect.height > 1)
}

const overlaps = (a: DOMRect, b: DOMRect): boolean =>
  a.left < b.right - 0.5 &&
  b.left < a.right - 0.5 &&
  a.top < b.bottom - 0.5 &&
  b.top < a.bottom - 0.5

/** Pairs of header controls that overlap, and controls cut by the window's edges. */
function collisions(): string[] {
  const boxes = headerControls()
  const found: string[] = []
  boxes.forEach((a, i) =>
    boxes.slice(i + 1).forEach(b => {
      if (overlaps(a.rect, b.rect)) found.push(`${a.name} × ${b.name}`)
    })
  )
  for (const { name, rect } of boxes) {
    if (rect.left < -0.5 || rect.right > innerWidth + 0.5) found.push(`${name} off screen`)
  }
  for (const input of document.querySelectorAll<HTMLInputElement>('.range-input')) {
    if (input.scrollWidth > input.clientWidth + 1) found.push(`${input.value} cut`)
  }
  return found
}

describe('the shell in a browser', () => {
  let undo: (() => void)[] = []
  afterEach(async () => {
    undo.forEach(step => step())
    undo = []
    await touch(false)
  })

  describe('the header', () => {
    const sizes: { name: string; width: number; insets: number; touch: boolean }[] = [
      { name: 'a narrow phone', width: 320, insets: 0, touch: true },
      { name: 'a phone', width: 402, insets: 0, touch: true },
      { name: 'a phone on its side', width: 874, insets: 62, touch: true },
      { name: 'a small window beside insets', width: 641, insets: 62, touch: false },
      { name: 'a window with the range labels', width: 960, insets: 0, touch: false },
      { name: 'a desktop window', width: 1280, insets: 0, touch: false },
    ]
    for (const size of sizes) {
      it(`keeps every control whole and apart on ${size.name}`, async () => {
        await page.viewport(size.width, 800)
        await touch(size.touch)
        undo.push(sideInsets(size.insets))
        await openApp(`/timeline?${RANGE}`)
        await frames()

        expect(
          document.querySelector('.btn-refresh')?.getBoundingClientRect().width
        ).toBeGreaterThanOrEqual(40)
        expect(collisions()).toEqual([])
      })
    }
  })

  describe('the desktop title bar', () => {
    /** The page as `index.html` marks it in the desktop app on `platform`. */
    function desktop(platform: 'macos' | 'windows'): void {
      const classes = ['tauri', ...(platform === 'windows' ? ['frameless'] : [])]
      document.documentElement.classList.add(...classes)
      undo.push(() => document.documentElement.classList.remove(...classes))
    }

    const top = (selector: string): number =>
      document.querySelector(selector)?.getBoundingClientRect().top ?? Number.NaN

    /** The caption buttons the app draws on Windows, and their bottom. */
    function captionButtons(): { rects: DOMRect[]; bottom: number } {
      const rects = [...document.querySelectorAll('app-window-controls .control')].map(button =>
        button.getBoundingClientRect()
      )
      return { rects, bottom: Math.max(...rects.map(rect => rect.bottom)) }
    }

    it('leaves the traffic lights a strip above the header’s row on macOS', async () => {
      await page.viewport(1440, 960)
      desktop('macos')
      await openApp(`/timeline?${RANGE}`)
      await frames()

      expect(top('app-header .header-inner')).toBe(28)
    })

    for (const size of [
      { name: 'a desktop window', width: 1440 },
      { name: 'a window as narrow as a phone', width: 402 },
    ]) {
      it(`puts the header's row below the caption buttons on Windows, in ${size.name}`, async () => {
        await page.viewport(size.width, 960)
        desktop('windows')
        await openApp(`/timeline?${RANGE}`)
        await frames()
        const buttons = captionButtons()

        // Flush in the window's top right corner, at the caption's full height.
        expect(buttons.rects.map(rect => [rect.top, rect.height])).toEqual([
          [0, 32],
          [0, 32],
          [0, 32],
        ])
        expect(buttons.rects.at(-1)?.right).toBe(innerWidth)
        // The header's row starts below them, as on macOS below the traffic lights.
        expect(top('app-header .header-inner')).toBe(buttons.bottom)
        expect(
          headerControls()
            .filter(({ rect }) => buttons.rects.some(button => overlaps(rect, button)))
            .map(({ name }) => name)
        ).toEqual([])
        expect(collisions()).toEqual([])
      })
    }
  })

  /** Every field people type in, whatever its class. */
  const fieldSizes = (): string[] =>
    [...document.querySelectorAll('input, textarea, select')]
      .filter(field => !(field instanceof HTMLInputElement) || TEXT_INPUTS.has(field.type))
      .map(field => getComputedStyle(field).fontSize)
  const TEXT_INPUTS = new Set(['text', 'search', 'url', 'email', 'password', 'number', 'tel'])

  it('gives every field text a touch screen does not zoom into', async () => {
    await page.viewport(402, 800)
    await touch(true)
    await openApp(`/timeline?${RANGE}`)
    await frames()
    const appFields = fieldSizes()
    // The settings' fields are Material's, which the desktop app's source pane shows.
    const fixture = TestBed.createComponent(MaterialField)
    fixture.detectChanges()
    await frames()

    const sizes = [...appFields, ...fieldSizes()]
    expect(sizes.length).toBeGreaterThanOrEqual(4)
    expect(sizes.filter(size => Number.parseFloat(size) < 16)).toEqual([])
  })

  it('keeps the fields’ own text size where the pointer hovers', async () => {
    await page.viewport(1280, 800)
    await openApp(`/timeline?${RANGE}`)
    await frames()

    expect(fieldSizes()).toEqual(['14px', '14px', '14.5px'])
  })

  it('refreshes only the visible range by keyboard and locks both actions while waiting', async () => {
    await page.viewport(320, 640)
    const url = '/timeline?from=2026-05-01&to=2026-05-18'
    const { backend, router } = await openApp(url)
    const collect = document.querySelector<HTMLButtonElement>('.btn-collect')!
    const refresh = document.querySelector<HTMLButtonElement>('.btn-refresh')!
    collect.focus()
    await userEvent.keyboard('{Tab}')
    expect(document.activeElement).toBe(refresh)
    expect(refresh.getAttribute('aria-label')).toBe('Refresh visible range')

    let release = (): void => undefined
    backend.collectGate = new Promise(resolve => (release = resolve))
    const before = backend.requests.length
    try {
      await userEvent.keyboard('{Enter}')
      await expect.poll(() => refresh.disabled).toBe(true)
      expect(collect.disabled).toBe(true)
      expect(collect.getAttribute('aria-busy')).toBe('true')
      expect(
        document.querySelector('app-collection-status [role="status"]')?.textContent
      ).toContain('Collecting activity')
      expect(collisions()).toEqual([])
      refresh.click()
      expect(backend.requests.slice(before)).toStrictEqual([
        { ...localDayRange('2026-05-01', '2026-05-18'), mode: 'force' },
      ])
    } finally {
      release()
    }
    await expect.poll(() => refresh.disabled).toBe(false)
    expect(router.url).toBe(url)
  })

  it('keeps incomplete activity clear of the timeline and both Collect controls on a phone', async () => {
    await page.viewport(320, 640)
    const backend = new MockBackendTransport()
    backend.activityResponses = [incompleteLog]
    backend.activityResponse = incompleteLog
    backend.collectResponse = incompleteLog
    const url = '/timeline?from=2026-05-01&to=2026-05-18'
    const { router } = await openApp(url, { backend })
    await frames()

    const warning = document.querySelector<HTMLElement>('app-collection-status .incomplete')!
    const range = document.querySelector<HTMLButtonElement>('.range-pill button')!
    const collect = document.querySelector<HTMLButtonElement>('.btn-collect')!
    const timeline = document.querySelector('app-timeline')!.getBoundingClientRect()
    const bounds = warning.getBoundingClientRect()
    expect(bounds.height).toBeGreaterThan(0)
    expect(bounds.top).toBeGreaterThanOrEqual(timeline.bottom - 0.5)
    const navigation = document.querySelector('.view-nav')!.getBoundingClientRect()
    expect(bounds.bottom).toBeLessThanOrEqual(navigation.top)
    expect(navigation.bottom).toBeLessThanOrEqual(innerHeight)
    expect(warning.scrollWidth).toBeLessThanOrEqual(warning.clientWidth)
    const refresh = document.querySelector<HTMLButtonElement>('.btn-refresh')!
    for (const button of [range, collect, refresh]) {
      expect(button.disabled).toBe(false)
      expect(button.getBoundingClientRect().bottom).toBeLessThanOrEqual(bounds.top)
    }

    TestBed.inject(NoticeService).show({ origin: 'export', failure: failure('Export failed') })
    await expect.poll(() => noticeBounds()?.height ?? 0).toBeGreaterThan(0)
    const pill = range.closest('.range-pill')!
    expect(noticeBounds()!.bottom).toBeLessThanOrEqual(pill.getBoundingClientRect().top)

    const before = backend.requests.length
    const own = localDayRange('2026-05-01', '2026-05-18')
    warning.focus()
    await userEvent.keyboard('{Tab}')
    expect(document.activeElement).toBe(range)
    await userEvent.keyboard('{Enter}')
    await expect.poll(() => backend.requests.slice(before)).toEqual([own])
    expect(router.url).toBe(url)

    backend.collectResponse = activityLog
    backend.activityResponse = activityLog
    await expect.poll(() => collect.disabled).toBe(false)
    collect.click()
    await expect.poll(() => warning.isConnected).toBe(false)
    expect(backend.requests.slice(before)).toEqual([own, own])
    expect(router.url).toBe(url)
  })

  it('keeps notices above a restored warning until a complete update frees that space', async () => {
    await page.viewport(1280, 800)
    const backend = new MockBackendTransport()
    backend.activityResponses = [incompleteLog]
    backend.activityResponse = incompleteLog
    await openApp('/timeline', { backend })
    TestBed.inject(NoticeService).show({ origin: 'export', failure: failure('Export failed') })
    await expect.poll(() => noticeBounds()?.height ?? 0).toBeGreaterThan(0)

    expect(document.querySelector('.range-pill')).toBeNull()
    const warning = document.querySelector('app-collection-status .incomplete')!
    const top = warning.getBoundingClientRect().top
    expect(noticeBounds()!.bottom).toBeLessThanOrEqual(top)

    backend.activityResponse = activityLog
    backend.publish()
    await expect.poll(() => warning.isConnected).toBe(false)
    await expect.poll(() => noticeBounds()?.bottom).toBeGreaterThan(top)
  })

  it('keeps a notice above the collection’s card, also when the card grows', async () => {
    await page.viewport(402, 800)
    const backend = new MockBackendTransport()
    const failed = {
      start: activityLog.meta.start,
      end: activityLog.meta.end,
      error: 'GitLab unreachable: connection refused',
    }
    backend.activityResponses = [failed]
    backend.activityResponse = failed
    await openApp(`/timeline?${RANGE}`, { backend })
    TestBed.inject(NoticeService).show({
      origin: 'export',
      failure: failure('Export failed: the backend did not answer'),
    })
    await frames()
    const card = document.querySelector<HTMLElement>('app-collection-status .toast')
    expect(card).not.toBeNull()
    await expect.poll(() => noticeBounds()?.height ?? 0).toBeGreaterThan(0)
    expect(noticeBounds()!.bottom).toBeLessThanOrEqual(card!.getBoundingClientRect().top)

    // The card's text wraps onto more lines without anything it says changing (a font coming in).
    card!.style.letterSpacing = '0.3em'
    await frames()
    await expect
      .poll(() => card!.getBoundingClientRect().top - noticeBounds()!.bottom)
      .toBeGreaterThanOrEqual(0)
  })

  it('slides the details in on a phone', async () => {
    await page.viewport(402, 800)
    const { router } = await openApp(`/timeline?${RANGE}`)
    const [entry] = activityLog.entries
    const event = encodeURIComponent(`${entry?.source}/default/${entry?.id}`)

    await router.navigateByUrl(`/timeline?${RANGE}&event=${event}`)
    await frames()

    const flyout = document.querySelector('app-event-detail .flyout')
    expect(flyout).not.toBeNull()
    const slides = flyout!
      .getAnimations()
      .map(animation => (animation instanceof CSSAnimation ? animation.animationName : null))
    expect(slides).toEqual(['motion-page-from-right'])
  })

  it('leaves room below the line for the descenders of a button’s label', async () => {
    await page.viewport(1280, 800)
    await openApp(`/timeline?${RANGE}`)
    const label = document.createElement('span')
    label.textContent = 'gypsy'
    Object.assign(label.style, { overflow: 'hidden', textOverflow: 'ellipsis', minWidth: '0' })
    const button = document.querySelector('.btn-collect')
    button?.append(label)
    await frames()

    const style = getComputedStyle(label)
    const context = document.createElement('canvas').getContext('2d')!
    context.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`
    const metrics = context.measureText('gypsy')
    const box = label.getBoundingClientRect()
    const content = metrics.fontBoundingBoxAscent + metrics.fontBoundingBoxDescent
    // The line box centres the font's own box; below its baseline the label keeps this much.
    const belowBaseline = (box.height - content) / 2 + metrics.fontBoundingBoxDescent
    expect(belowBaseline).toBeGreaterThanOrEqual(metrics.actualBoundingBoxDescent)
  })
})
