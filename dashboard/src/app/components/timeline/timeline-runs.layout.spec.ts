/// <reference types="@vitest/browser-playwright" />
import { describe, expect, it } from 'vitest'
import { page } from 'vitest/browser'
import type { ActivityEntry, ActivityLog, FigmaEntry, GitEntry } from '../../generated/activity'
import {
  MockBackendTransport,
  figmaEntries,
  providerInfo,
  providersResponse,
} from '../../testing/activity-fixtures'
import { openApp } from '../../testing/app'

const at = (hour: number, minute: number): string =>
  new Date(2026, 4, 18, hour, minute).toISOString()

function autosave(id: string, hour: number, minute: number): FigmaEntry {
  return {
    ...figmaEntries.edited,
    id: `FILEkey0001:version:${id}`,
    versionId: id,
    timestamp: at(hour, minute),
    project: 'Foundations',
    runStart: { kind: 'afterVersion', versionId: '90' },
  }
}

const commit: GitEntry = {
  source: 'git',
  connection: 'default',
  id: 'below',
  type: 'committed',
  hash: 'below',
  timestamp: at(9, 0),
  message: 'A commit below the run',
  author: 'Dev',
  repo: 'demo',
}

const run = [autosave('12', 11, 12), autosave('11', 10, 31)]

function log(entries: ActivityEntry[]): ActivityLog {
  return {
    meta: {
      generated: at(20, 0),
      start: new Date(2026, 4, 18).toISOString(),
      end: new Date(2026, 4, 19).toISOString(),
    },
    summary: {
      connections: [
        { connection: { source: 'git', name: 'default' }, count: 1 },
        { connection: { source: 'figma', name: 'design' }, count: entries.length - 1 },
      ],
      mergedCount: 0,
    },
    entries,
  }
}

const root = (): HTMLElement => document.querySelector('app-timeline .timeline-scroll')!
const row = (key: string): HTMLElement | null =>
  root().querySelector<HTMLElement>(`[data-entry="${key}"]`)
const runKey = `figma/design/${run.at(-1)!.id}`

function afterPaint(): Promise<void> {
  return new Promise(resolve => requestAnimationFrame(() => setTimeout(resolve)))
}

async function open(width: number): Promise<MockBackendTransport> {
  await page.viewport(width, 800)
  const backend = new MockBackendTransport()
  backend.providersResponse = {
    ...providersResponse,
    providers: [
      ...providerInfo,
      { ...providerInfo[0]!, connection: { source: 'figma', name: 'design' }, label: 'Figma' },
    ],
  }
  backend.activityResponse = log([...run, commit])
  backend.activityResponses = [log([...run, commit])]
  await openApp('/timeline?from=2026-05-18&to=2026-05-18', { backend })
  await expect.poll(() => row(runKey)).not.toBeNull()
  await expect.poll(() => document.querySelector('.day-rise')).toBeNull()
  for (let i = 0; i < 3; i++) await afterPaint()
  return backend
}

describe('a run of autosaves in the Timeline', () => {
  for (const width of [1280, 390]) {
    it(`shows as one row as tall as any other, its count inside it, at ${width}px`, async () => {
      await open(width)
      const button = row(runKey)!
      const other = row('git/default/below')!

      expect(root().querySelectorAll('[data-entry^="figma/"]')).toHaveLength(1)
      const count = button.querySelector<HTMLElement>('.run-count')!
      expect(count.textContent?.trim()).toBe('2×')
      const box = button.getBoundingClientRect()
      const chip = count.getBoundingClientRect()
      expect(chip.left).toBeGreaterThanOrEqual(box.left)
      expect(chip.right).toBeLessThanOrEqual(box.right)
      expect(count.scrollWidth).toBeLessThanOrEqual(count.clientWidth + 1)
      expect(Math.abs(box.height - other.getBoundingClientRect().height)).toBeLessThanOrEqual(1)
    })
  }

  it('keeps its row, with no removal left behind, as a newer autosave joins it', async () => {
    const backend = await open(1280)
    const before = row(runKey)!

    backend.activityResponse = log([autosave('13', 11, 40), ...run, commit])
    backend.publish()
    await expect
      .poll(() => row(runKey)?.querySelector('.run-count')?.textContent?.trim())
      .toBe('3×')

    expect(row(runKey)).toBe(before)
    expect(document.querySelectorAll('.timeline-ghost')).toHaveLength(0)
  })
})
