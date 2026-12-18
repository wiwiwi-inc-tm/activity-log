/// <reference types="@vitest/browser-playwright" />
import { TestBed } from '@angular/core/testing'
import { describe, expect, it, vi } from 'vitest'
import { page, userEvent } from 'vitest/browser'
import { ActivitySelection } from '../../services/activity-selection.service'
import { ActivityBackendClient } from '../../services/backend/backend-client'
import { RuntimeEnvironmentService } from '../../services/backend/runtime-environment.service'
import { activityLog, MockBackendTransport } from '../../testing/activity-fixtures'
import { openApp, type OpenApp } from '../../testing/app'
import { waitForLayout } from '../../testing/layout'

const field = (): ReturnType<typeof page.getByRole> =>
  page.getByRole('searchbox', { name: 'Filter activity' })
const results = (): ReturnType<typeof page.getByRole> =>
  page.getByRole('region', { name: 'Find results' })
const hits = (): HTMLButtonElement[] => [
  ...document.querySelectorAll<HTMLButtonElement>('app-find-results .hit'),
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

describe('Find above the Timeline', () => {
  it('finds an author absent from the filter and restores the same button on close', async () => {
    const { router, backend } = await openTimeline(1280)
    const calls = backend.requests.length
    await field().fill('Laya')
    await expect.element(results()).toBeVisible()
    const hit = hits()[0]!
    expect(hit.textContent).toContain('Repair sign-in')
    expect(backend.requests).toHaveLength(calls)
    expect(TestBed.inject(ActivitySelection).exportedEntries()).toEqual([])
    await waitForLayout()
    for (let i = 0; i < 6 && document.activeElement !== hit; i++) await userEvent.keyboard('{Tab}')
    expect(document.activeElement).toBe(hit)
    await userEvent.keyboard('{Enter}')
    await expect.poll(() => document.activeElement?.id).toBe('event-detail-title')
    expect(router.url).toContain('q=Laya')
    await userEvent.keyboard('{Escape}')
    await expect.poll(() => document.activeElement).toBe(hit)
    expect(router.url).toBe('/timeline?q=Laya')
    await userEvent.keyboard('{Escape}')
    await expect.element(results()).not.toBeInTheDocument()
    await expect.element(field()).toHaveValue('Laya')
    await expect.element(field()).toHaveFocus()
    await userEvent.keyboard('{Escape}')
    await expect.element(field()).toHaveValue('')
  })

  it('puts Related below direct results, leaves the list alone and fits a phone', async () => {
    await openTimeline(390)
    vi.spyOn(TestBed.inject(RuntimeEnvironmentService), 'isTauri').mockReturnValue(true)
    const related = vi
      .spyOn(TestBed.inject(ActivityBackendClient), 'findRelated')
      .mockResolvedValue({ indices: [0] })
    await field().fill('login trouble')
    await userEvent.keyboard('{Enter}')
    await expect.poll(() => hits().length).toBe(2)
    expect(hits()[0]?.textContent).toContain('checkout')
    expect(hits()[1]?.previousElementSibling?.textContent).toContain('Related')
    expect(hits()[1]?.textContent).toContain('Repair sign-in')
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
    await page.viewport(1280, 800)
    await waitForLayout()
    await page.getByRole('button', { name: 'Find', exact: true }).click()
    expect(related).toHaveBeenCalledTimes(1)
    const dismiss = page.getByRole('button', { name: 'Dismiss results' })
    await dismiss.hover()
    await expect
      .poll(() => document.querySelector('.cdk-overlay-container')?.textContent)
      .toContain('Dismiss results')
    await dismiss.click()
    await expect.element(field()).toHaveValue('login trouble')
    await expect.element(results()).not.toBeInTheDocument()
  })
})
