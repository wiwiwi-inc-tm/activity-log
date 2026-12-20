/// <reference types="@vitest/browser-playwright" />
import { TestBed } from '@angular/core/testing'
import { describe, expect, it, vi } from 'vitest'
import { page, userEvent } from 'vitest/browser'
import { SmartSuggestions } from '../../services/smart-suggestions.service'
import { ActivitySelection } from '../../services/activity-selection.service'
import { ActivityBackendClient } from '../../services/backend/backend-client'
import { RuntimeEnvironmentService } from '../../services/backend/runtime-environment.service'
import { activityLog, MockBackendTransport } from '../../testing/activity-fixtures'
import { openApp, type OpenApp } from '../../testing/app'
import { waitForLayout } from '../../testing/layout'

const field = (): ReturnType<typeof page.getByRole> =>
  page.getByRole('searchbox', { name: 'Filter activity' })
const hits = (): HTMLButtonElement[] => [
  ...document.querySelectorAll<HTMLButtonElement>('app-timeline .timeline .entry'),
]

async function openTimeline(width: number): Promise<OpenApp> {
  await page.viewport(width, 800)
  const backend = new MockBackendTransport()
  const [git, jira] = activityLog.entries
  if (git.source !== 'git' || git.type !== 'committed' || jira.source !== 'jira')
    throw new Error('fixture')
  const log = {
    ...activityLog,
    entries: [
      { ...git, author: 'Laya', message: 'Repair sign-in after a password reset' },
      { ...jira, key: 'PAY-42', title: 'Login trouble on the checkout page' },
    ],
  }
  backend.activityResponses = [log]
  backend.activityResponse = backend.collectResponse = log
  const app = await openApp('/timeline', { backend })
  await expect.poll(() => document.querySelectorAll('.entry-row').length).toBe(2)
  await waitForLayout()
  return app
}

describe('Find in the Timeline', () => {
  it.each([1440, 900, 390])(
    'aligns the field with the day card at %i px and shows each match once',
    async width => {
      await openTimeline(width)
      const input = document.querySelector('.search-field')!
      const checkEdges = (): void => {
        const fieldBox = input.getBoundingClientRect()
        const card = document.querySelector('.entries')!.getBoundingClientRect()
        expect(Math.abs(fieldBox.left - card.left)).toBeLessThan(1)
        expect(Math.abs(fieldBox.right - card.right)).toBeLessThan(1)
      }
      checkEdges()
      const top = page.getByRole('feed').element().getBoundingClientRect().top
      await field().fill('login')
      await expect.element(page.getByText('Top match')).toBeVisible()
      await waitForLayout()
      checkEdges()
      expect(hits()).toHaveLength(1)
      expect(hits()[0]?.textContent).toContain('checkout')
      expect(page.getByRole('feed').element().getBoundingClientRect().top).toBe(top)
    }
  )

  it('opens the actual author match by click and restores focus on close', async () => {
    const { router, backend } = await openTimeline(1280)
    const calls = backend.requests.length
    await field().fill('Laya')
    await expect.element(page.getByText('Top match')).toBeVisible()
    const hit = hits()[0]!
    expect(hit.textContent).toContain('Repair sign-in')
    expect(backend.requests).toHaveLength(calls)
    expect(TestBed.inject(ActivitySelection).exportedEntries()).toEqual([])
    await userEvent.click(hit)
    await expect.poll(() => document.activeElement?.id).toBe('event-detail-title')
    expect(router.url).toContain('q=Laya')
    expect(TestBed.inject(ActivitySelection).selectedEntry()?.source).toBe('git')
    await userEvent.keyboard('{Escape}')
    await expect.poll(() => document.activeElement).toBe(hit)
    expect(router.url).toBe('/timeline?q=Laya')
    await userEvent.keyboard('{Escape}')
    await expect.element(field()).toHaveValue('Laya')
    await expect.element(field()).toHaveFocus()
    await userEvent.keyboard('{Escape}')
    await expect.element(field()).toHaveValue('')
  })

  it('opens the best match on Enter after results arrive', async () => {
    await openTimeline(1280)
    await field().fill('login')
    await expect.element(page.getByText('Top match')).toBeVisible()
    await userEvent.keyboard('{Enter}')
    await expect.poll(() => document.activeElement?.id).toBe('event-detail-title')
    expect(TestBed.inject(ActivitySelection).selectedEntry()?.source).toBe('jira')
  })

  it('uses the day cards for activity questions and reports missing or invalid days', async () => {
    await openTimeline(1280)
    vi.spyOn(TestBed.inject(RuntimeEnvironmentService), 'isTauri').mockReturnValue(true)
    vi.spyOn(TestBed.inject(ActivityBackendClient), 'setSmartSuggestions').mockResolvedValue(true)
    await TestBed.inject(SmartSuggestions).change(true)
    const model = vi.spyOn(TestBed.inject(ActivityBackendClient), 'findRelated')
    model.mockResolvedValueOnce({ intent: 'greeting' }).mockResolvedValue({ intent: 'overview' })
    await field().fill('Hey there')
    await expect.element(page.getByText('Hello!', { exact: true })).toBeVisible()
    expect(hits()).toHaveLength(0)
    await field().fill('What kept me busy at 18 May? ')
    await expect.element(page.getByText(/Recent activity · 2 events/)).toBeVisible()
    expect(hits()).toHaveLength(2)
    await userEvent.keyboard('{ArrowDown}')
    expect(document.activeElement).toBe(hits()[0])
    await userEvent.keyboard('{ArrowDown}')
    expect(document.activeElement).toBe(hits()[1])
    await userEvent.keyboard('{ArrowUp}{ArrowUp}')
    await expect.element(field()).toHaveFocus()
    await field().fill('What kept me busy 20 november?')
    await expect.element(page.getByText(/20 November 2026 is outside/)).toBeVisible()
    expect(hits()).toHaveLength(0)
    await field().fill('31 November')
    await expect.element(page.getByText('Invalid date')).toBeVisible()
    await field().fill('17 May')
    await expect.element(page.getByText(/No matches on .*17 May 2026/)).toBeVisible()
    expect(model).toHaveBeenCalledTimes(2)
  })

  it('merges Related into the same phone list, keeps exports literal and opens the related event', async () => {
    await openTimeline(390)
    vi.spyOn(TestBed.inject(RuntimeEnvironmentService), 'isTauri').mockReturnValue(true)
    vi.spyOn(TestBed.inject(ActivityBackendClient), 'setSmartSuggestions').mockResolvedValue(true)
    await TestBed.inject(SmartSuggestions).change(true)
    const related = vi
      .spyOn(TestBed.inject(ActivityBackendClient), 'findRelated')
      .mockResolvedValue({ indices: [0] })
    // Let live results settle. Enter after the debounce would open the first row.
    await field().fill('login trouble')
    await expect.element(page.getByText('Related', { exact: true })).toBeVisible()
    expect(hits()).toHaveLength(2)
    expect(document.querySelectorAll('.entries')).toHaveLength(1)
    expect(
      TestBed.inject(ActivitySelection)
        .exportedEntries()
        .map(row => row.source)
    ).toEqual(['jira'])
    await waitForLayout()
    for (const hit of hits()) {
      expect(hit.scrollWidth).toBeLessThanOrEqual(hit.clientWidth)
      expect(hit.getBoundingClientRect().right).toBeLessThanOrEqual(390)
    }
    expect(related).toHaveBeenCalledTimes(1)
    await page.getByRole('button', { name: /Repair sign-in/ }).click()
    await expect.poll(() => document.activeElement?.id).toBe('event-detail-title')
    expect(TestBed.inject(ActivitySelection).selectedEntry()?.source).toBe('git')
  })
})
