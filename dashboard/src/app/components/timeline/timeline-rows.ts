import type { DayGroup } from '../../models/day-group'
import type { EntryKey } from '../../providers/connection'
import type { EntryUiAdapter } from '../../providers/types'
import { busyMarkerOf } from '../../providers/utils'
import { longDayLabel, relativeDayLabel, type DayKey } from '../../utils/local-day'
import { sourceLogo, type BrandIcon } from '../provider-icon/provider-icon.component'

/**
 * One row of the list: an entry, or a run of entries next to each other that share their
 * `run` key (a file's autosaves), with what the row shows worked out once.
 */
export interface TimelineRow {
  /** The entry the row shows: the run's first, its newest. */
  readonly entry: EntryUiAdapter
  /** The row's entries in list order: the entry alone, or the run. */
  readonly members: readonly EntryUiAdapter[]
  /**
   * The row's key: the trackKey of its last member, which stays as newer entries join the run at
   * its top, so the row keeps its place in the virtual list and its motion.
   */
  readonly key: EntryKey
  /** The run's size; null for a single entry. */
  readonly count: number | null
  readonly meta: string
  /** A run's times, oldest to newest, `09:58–11:40`, which the row keeps whole; null alone. */
  readonly span: string | null
  readonly ariaLabel: string
  /** The source's logo for the badge; null when it shows `entry.badge.icon` instead. */
  readonly logo: BrandIcon | null
  /** Tentative and free meetings get a tag. */
  readonly busy: { readonly label: string; readonly className: string } | null
}

export interface TimelineDay {
  readonly date: DayKey
  /** `Monday, 16 November 2026` */
  readonly label: string
  /** `Today` or `Yesterday`, else null. */
  readonly relative: string | null
  /** `3 events` */
  readonly count: string
  readonly rows: readonly TimelineRow[]
}

const BUSY_TAGS = { tentative: 'Tentative', free: 'Free' } as const

export function timelineRow(entry: EntryUiAdapter): TimelineRow {
  const marker = busyMarkerOf(entry.busyStatus)
  const status = [marker, entry.joinUrl ? 'online meeting' : null].filter(Boolean).join(', ')
  const details = status ? ` (${status})` : ''
  return {
    entry,
    members: [entry],
    key: entry.trackKey,
    count: null,
    meta: entry.meta,
    span: null,
    ariaLabel: `Open ${badgeLabels(entry)} event: ${entry.title}${details} at ${entry.timeLabel}`,
    logo: sourceLogo(entry.badge.source),
    busy: marker && { label: BUSY_TAGS[marker], className: `busy-tag is-${marker}` },
  }
}

/** A run of two or more entries, newest first, shown as one row. */
function runRow(members: Readonly<Members>): TimelineRow {
  const newest = members[0]
  const oldest = members.at(-1) ?? newest
  const plural = newest.run?.plural ?? 'events'
  return {
    entry: newest,
    members,
    key: oldest.trackKey,
    count: members.length,
    meta: newest.meta,
    span: `${oldest.timeLabel}–${newest.timeLabel}`,
    ariaLabel: `Open ${members.length} ${badgeLabels(newest)} ${plural}: ${newest.title}, ${oldest.timeLabel} to ${newest.timeLabel}`,
    logo: sourceLogo(newest.badge.source),
    busy: null,
  }
}

function badgeLabels(entry: EntryUiAdapter): string {
  return entry.badges.map(badge => badge.label).join(' and ')
}

/** The day's entries as rows: neighbours with one `run` key join one row. */
type Members = [EntryUiAdapter, ...EntryUiAdapter[]]

function runsOf(entries: readonly EntryUiAdapter[]): Members[] {
  const runs: Members[] = []
  for (const entry of entries) {
    const last = runs.at(-1)
    const key = entry.run?.key
    if (last && key !== undefined && last[0].run?.key === key) last.push(entry)
    else runs.push([entry])
  }
  return runs
}

function sameRows(a: readonly TimelineRow[], b: readonly TimelineRow[]): boolean {
  return a.length === b.length && a.every((row, index) => row === b[index])
}

function sameMembers(a: readonly EntryUiAdapter[], b: readonly EntryUiAdapter[]): boolean {
  return a.length === b.length && a.every((entry, index) => entry === b[index])
}

function timelineDay(
  date: DayKey,
  relative: string | null,
  rows: readonly TimelineRow[]
): TimelineDay {
  const count = rows.reduce((total, row) => total + row.members.length, 0)
  return {
    date,
    label: longDayLabel(date),
    relative,
    count: `${count} ${count === 1 ? 'event' : 'events'}`,
    rows,
  }
}

/**
 * The list, ready to draw, from one answer to the next: the template binds plain values, not
 * per-row function calls, and what did not change keeps its objects.
 */
export class TimelineRows {
  /** Rows by entry: an entry kept across answers and filters keeps its row's strings. */
  private readonly rows = new WeakMap<EntryUiAdapter, TimelineRow>()
  /** Runs last drawn by key: a run whose entries are the same keeps its row. */
  private runs = new Map<EntryKey, TimelineRow>()
  /**
   * The days last drawn. A day whose rows are the same objects as before stays the same object,
   * so its list is not compared row by row again when another day changes.
   */
  private drawn = new Map<DayKey, TimelineDay>()

  /** The days of `groups`, labelled relative to `today`. */
  days(groups: readonly DayGroup<EntryUiAdapter>[], today: DayKey): TimelineDay[] {
    const drawn = new Map<DayKey, TimelineDay>()
    const runs = new Map<EntryKey, TimelineRow>()
    const days = groups.map(group => {
      const rows = runsOf(group.entries).map(members => {
        if (members.length === 1) return this.rowOf(members[0])
        const row = this.runOf(members)
        runs.set(row.key, row)
        return row
      })
      const previous = this.drawn.get(group.date)
      const relative = relativeDayLabel(group.date, today)
      const day =
        previous && previous.relative === relative && sameRows(previous.rows, rows)
          ? previous
          : timelineDay(group.date, relative, rows)
      drawn.set(group.date, day)
      return day
    })
    this.drawn = drawn
    this.runs = runs
    return days
  }

  private runOf(members: Readonly<Members>): TimelineRow {
    const previous = this.runs.get((members.at(-1) ?? members[0]).trackKey)
    return previous && sameMembers(previous.members, members) ? previous : runRow(members)
  }

  private rowOf(entry: EntryUiAdapter): TimelineRow {
    let row = this.rows.get(entry)
    if (!row) {
      row = timelineRow(entry)
      this.rows.set(entry, row)
    }
    return row
  }
}
