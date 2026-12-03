import { describe, expect, it } from 'vitest'
import type { DayGroup } from '../../models/day-group'
import { createEntryAdapter } from '../../providers/provider-adapter'
import type { EntryUiAdapter } from '../../providers/types'
import { activityLog, figmaEntries } from '../../testing/activity-fixtures'
import type { DayKey } from '../../utils/local-day'
import { TimelineRows, timelineRow } from './timeline-rows'

const [git, jira] = activityLog.entries.map(createEntryAdapter)

const meeting = (
  title: string,
  busyStatus: 'tentative' | 'busy',
  joinUrl?: string
): EntryUiAdapter =>
  createEntryAdapter({
    source: 'outlook',
    connection: 'default',
    id: title,
    timestamp: '2026-05-18T09:00:00Z',
    title,
    durationMinutes: 30,
    busyStatus,
    meetingWeight: busyStatus,
    joinUrl,
  })

/** Fresh group objects each time, as each answer and each filter makes them. */
const groups = (...days: [DayKey, EntryUiAdapter[]][]): DayGroup<EntryUiAdapter>[] =>
  days.map(([date, entries]) => ({ date, entries: [...entries] }))

describe('timelineRow', () => {
  it('names the source, the title, the meeting status and the time', () => {
    const call = timelineRow(meeting('Call', 'tentative', 'https://zoom.us/j/1'))

    expect(call.ariaLabel).toMatch(/^Open Outlook event: Call \(tentative, online meeting\) at /)
    expect(call.busy).toEqual({ label: 'Tentative', className: 'busy-tag is-tentative' })
  })

  it('tags no busy meeting', () => {
    const sync = timelineRow(meeting('Sync', 'busy'))

    expect(sync.busy).toBeNull()
    expect(sync.ariaLabel).toMatch(/event: Sync at /)
  })
})

describe('TimelineRows', () => {
  it('keeps an entry’s row across answers and filters', () => {
    const rows = new TimelineRows()

    const [first] = rows.days(groups(['2026-05-18', [git, jira]]), '2026-05-18')
    const [again] = rows.days(groups(['2026-05-18', [jira]]), '2026-05-18')

    expect(again?.rows[0]).toBe(first?.rows[1])
  })

  it('keeps a day whose rows are the same objects, while another day changes', () => {
    const rows = new TimelineRows()
    const before = rows.days(groups(['2026-05-18', [jira]], ['2026-05-17', [git]]), '2026-05-18')

    const after = rows.days(
      groups(['2026-05-18', [jira, meeting('New', 'busy')]], ['2026-05-17', [git]]),
      '2026-05-18'
    )

    expect(after[1]).toBe(before[1])
    expect(after[0]).not.toBe(before[0])
    expect(after[0]?.count).toBe('2 events')
  })

  it('makes a new day when its relative label changes at midnight', () => {
    const rows = new TimelineRows()
    const [today] = rows.days(groups(['2026-05-18', [git]]), '2026-05-18')

    const [yesterday] = rows.days(groups(['2026-05-18', [git]]), '2026-05-19')
    const [older] = rows.days(groups(['2026-05-18', [git]]), '2026-05-20')

    expect(today).toMatchObject({
      relative: 'Today',
      label: 'Monday, 18 May 2026',
      count: '1 event',
    })
    expect(yesterday).not.toBe(today)
    expect(yesterday?.relative).toBe('Yesterday')
    expect(yesterday?.rows[0]).toBe(today?.rows[0])
    expect(older?.relative).toBeNull()
  })

  it('forgets days no longer drawn', () => {
    const rows = new TimelineRows()
    const [first] = rows.days(groups(['2026-05-18', [git]]), '2026-05-18')
    rows.days([], '2026-05-18')

    const [back] = rows.days(groups(['2026-05-18', [git]]), '2026-05-18')

    expect(back).not.toBe(first)
    expect(back?.rows[0]).toBe(first?.rows[0])
  })
})

describe('TimelineRows runs', () => {
  const autosave = (id: string, time: string, after?: string): EntryUiAdapter =>
    createEntryAdapter({
      ...figmaEntries.edited,
      id: `FILEkey0001:version:${id}`,
      versionId: id,
      timestamp: `2026-05-18T${time}:00Z`,
      runStart: after === undefined ? undefined : { kind: 'afterVersion', versionId: after },
    })
  const version = createEntryAdapter({
    ...figmaEntries.versionSaved,
    timestamp: '2026-05-18T10:30:00Z',
  })
  const c = autosave('13', '11:40', '20')
  const b = autosave('12', '11:12', '20')
  const a = autosave('11', '10:31', '20')
  const before = autosave('9', '09:12', '10')

  it('joins neighbouring autosaves of one run into one row keyed by its oldest entry', () => {
    const [day] = new TimelineRows().days(groups(['2026-05-18', [c, b, a, git]]), '2026-05-18')

    expect(day?.rows.map(row => row.members)).toEqual([[c, b, a], [git]])
    expect(day?.rows[0]).toMatchObject({
      entry: c,
      key: a.trackKey,
      count: 3,
      span: `${a.timeLabel}–${c.timeLabel}`,
    })
    expect(day?.rows[1]).toMatchObject({ key: git.trackKey, count: null })
    expect(day?.count).toBe('4 events')
  })

  it('ends a run where the run start differs, even with the version between filtered out', () => {
    const [shown] = new TimelineRows().days(groups(['2026-05-18', [a, before]]), '2026-05-18')
    const [withVersion] = new TimelineRows().days(
      groups(['2026-05-18', [a, version, before]]),
      '2026-05-18'
    )

    expect(shown?.rows.map(row => row.members)).toEqual([[a], [before]])
    expect(withVersion?.rows.map(row => row.members)).toEqual([[a], [version], [before]])
  })

  it('joins autosaves from the file’s start, and none whose start the backend could not tell', () => {
    const fromStart = (id: string, time: string): EntryUiAdapter =>
      createEntryAdapter({
        ...figmaEntries.edited,
        id: `FILEkey0001:version:${id}`,
        versionId: id,
        timestamp: `2026-05-18T${time}:00Z`,
        runStart: { kind: 'fileStart' },
      })
    const unknown = [autosave('31', '08:40'), autosave('30', '08:20')]
    const [day] = new TimelineRows().days(
      groups(['2026-05-18', [fromStart('41', '09:40'), fromStart('40', '09:20'), ...unknown]]),
      '2026-05-18'
    )

    expect(day?.rows.map(row => row.count)).toEqual([2, null, null])
  })

  it('ends a run at another entry between its autosaves', () => {
    const [day] = new TimelineRows().days(groups(['2026-05-18', [c, git, b]]), '2026-05-18')

    expect(day?.rows.map(row => row.count)).toEqual([null, null, null])
  })

  it('keeps the run’s key and row while newer autosaves join it', () => {
    const rows = new TimelineRows()
    const [first] = rows.days(groups(['2026-05-18', [b, a]]), '2026-05-18')
    const [same] = rows.days(groups(['2026-05-18', [b, a]]), '2026-05-18')
    const [grown] = rows.days(groups(['2026-05-18', [c, b, a]]), '2026-05-18')

    expect(same?.rows[0]).toBe(first?.rows[0])
    expect(grown?.rows[0]?.key).toBe(first?.rows[0]?.key)
    expect(grown?.rows[0]?.count).toBe(3)
  })
})
