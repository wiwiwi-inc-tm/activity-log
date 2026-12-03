import { computed, type Provider, signal, type WritableSignal } from '@angular/core'
import { provideRouter } from '@angular/router'
import { fireEvent, render, screen, within } from '@testing-library/angular'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { EntryKey } from '../../providers/connection'
import { SettingsDialogLauncher } from '../settings-dialog/settings-dialog-launcher.service'
import { createEntryAdapter } from '../../providers/provider-adapter'
import type { EntryUiAdapter } from '../../providers/types'
import { ActivityDataService } from '../../services/activity-data.service'
import { ActivitySelection } from '../../services/activity-selection.service'
import { ActivityViewStateService } from '../../services/activity-view-state.service'
import type { CollectionStatus } from '../../services/types'
import { stubLayoutObservers } from '../../testing/observers'
import type { DayKey } from '../../utils/local-day'
import {
  MockBackendTransport,
  activityLog,
  githubPullRequestEntry,
  provideMockBackend,
  figmaEntries,
} from '../../testing/activity-fixtures'
import { EventDetailComponent } from './event-detail.component'

interface OpenDetails {
  readonly event?: EntryKey | null
  readonly events?: readonly EntryKey[]
}

/**
 * The parts of the activity services the drawer uses (the URL's state, the collection, the
 * open entries), with the URL as two signals: opening, stepping and closing set them as the real
 * navigations would. One object stands for all three services, each reading its own members,
 * every member typed as the real one.
 */
type FakeActivity = Pick<
  ActivityViewStateService,
  | 'openEventKey'
  | 'openGroupKeys'
  | 'detailsOpen'
  | 'dateFrom'
  | 'dateTo'
  | 'showInGroup'
  | 'stepInGroup'
  | 'backToGroupList'
  | 'closeDetail'
> &
  Pick<ActivityDataService, 'isLoading' | 'meta' | 'hasNoSources' | 'collectionStatus'> &
  Pick<ActivitySelection, 'selectedEntry' | 'selectedEntries'> & {
    readonly openEventKey: WritableSignal<EntryKey | null>
    readonly openGroupKeys: WritableSignal<readonly EntryKey[]>
    readonly isLoading: WritableSignal<boolean>
  }

/** Where the settings show, which decides the layer on top (`TopLayer`). */
interface FakeSettings {
  readonly dialogOpen: WritableSignal<boolean>
  readonly pageOpen: WritableSignal<boolean>
}

function fakeActivity(entries: readonly EntryUiAdapter[], open: OpenDetails): FakeActivity {
  const openEventKey = signal<EntryKey | null>(open.event ?? null)
  const openGroupKeys = signal<readonly EntryKey[]>(open.events ?? [])
  const byKey = new Map(entries.map(entry => [entry.trackKey, entry]))
  const isLoading = signal(false)
  const navigated = (): Promise<boolean> => Promise.resolve(true)
  return {
    openEventKey,
    openGroupKeys,
    detailsOpen: computed(() => openEventKey() !== null || openGroupKeys().length > 0),
    // The collected range: the URL names none.
    dateFrom: signal<DayKey | null>('2026-11-01'),
    dateTo: signal<DayKey | null>('2026-11-30'),
    isLoading,
    meta: signal(activityLog.meta),
    hasNoSources: signal(false),
    collectionStatus: signal<CollectionStatus>({ kind: 'idle' }),
    selectedEntry: computed(() => {
      const key = openEventKey()
      return key === null ? null : (byKey.get(key) ?? null)
    }),
    selectedEntries: computed(() => {
      const keys = openGroupKeys()
      return keys.length === 0 ? null : keys.flatMap(key => byKey.get(key) ?? [])
    }),
    showInGroup: (key): Promise<boolean> => {
      openEventKey.set(key)
      return navigated()
    },
    stepInGroup: (key): Promise<boolean> => {
      openEventKey.set(key)
      return navigated()
    },
    backToGroupList: (): Promise<boolean> => {
      openEventKey.set(null)
      return navigated()
    },
    closeDetail: (): Promise<boolean> => {
      openEventKey.set(null)
      openGroupKeys.set([])
      return navigated()
    },
  }
}

async function renderDetails(
  entries: readonly EntryUiAdapter[],
  open: OpenDetails,
  providers: Provider[] = []
): Promise<{
  activity: FakeActivity
  settings: FakeSettings
  settle: () => Promise<void>
}> {
  const activity = fakeActivity(entries, open)
  const settings: FakeSettings = { dialogOpen: signal(false), pageOpen: signal(false) }
  const { fixture } = await render(EventDetailComponent, {
    providers: [
      provideRouter([]),
      ...providers,
      { provide: ActivityViewStateService, useValue: activity },
      { provide: ActivityDataService, useValue: activity },
      { provide: ActivitySelection, useValue: activity },
      { provide: SettingsDialogLauncher, useValue: settings },
    ],
  })
  return { activity, settings, settle: () => fixture.whenStable() }
}

describe('EventDetailComponent', () => {
  // The description measures its clamp with a `ResizeObserver`, which jsdom lacks.
  beforeEach(() => stubLayoutObservers())

  it('renders selected entry details as a named modal dialog', async () => {
    const entry = createEntryAdapter(activityLog.entries[0])
    await renderDetails([entry], { event: entry.trackKey })

    expect(screen.getByRole('dialog', { name: entry.title }).getAttribute('aria-modal')).toBe(
      'true'
    )
    expect(screen.getAllByRole('button', { name: /close event details/i })).toHaveLength(2)
  })

  it('offers no Share: only closing the details', async () => {
    const entry = createEntryAdapter(activityLog.entries[0])
    await renderDetails([entry], { event: entry.trackKey })

    const header = screen
      .getByRole('dialog', { name: entry.title })
      .querySelector('app-page-header')
    expect(
      [...(header?.querySelectorAll('button') ?? [])].map(button =>
        button.getAttribute('aria-label')
      )
    ).toEqual(['Close event details'])
    expect(screen.queryByRole('button', { name: /share/i })).toBeNull()
  })

  it('shows the busy status of a meeting', async () => {
    const entry = createEntryAdapter({
      source: 'outlook',
      connection: 'default',
      id: 'offsite',
      timestamp: '2026-11-17T09:00:00Z',
      title: 'Offsite',
      isOrganizer: false,
      durationMinutes: 60,
      busyStatus: 'working_elsewhere',
      meetingWeight: 'busy',
    })

    await renderDetails([entry], { event: entry.trackKey })

    expect(screen.getByText('Status').nextElementSibling?.textContent).toBe('Working elsewhere')
  })

  it('shows the role only when Outlook said it, never an unknown one as attendee', async () => {
    const meeting = {
      source: 'outlook' as const,
      connection: 'default',
      timestamp: '2026-11-17T09:00:00Z',
      title: 'Planning',
      organizer: 'Alex',
      durationMinutes: 30,
      meetingWeight: 'busy' as const,
    }
    const attended = createEntryAdapter({ ...meeting, id: 'attended', isOrganizer: false })
    const unknown = createEntryAdapter({ ...meeting, id: 'unknown' })

    const { activity } = await renderDetails([attended, unknown], { event: attended.trackKey })
    expect(screen.getByText('Role').nextElementSibling?.textContent).toBe('Attendee')

    activity.openEventKey.set(unknown.trackKey)
    await vi.waitFor(() => expect(screen.queryByText('Role')).toBeNull())
    expect(screen.getByText('Organizer').nextElementSibling?.textContent).toBe('Alex')
    expect(unknown.meta).not.toMatch(/attendee|organizer/)
  })

  it('closes on Escape', async () => {
    const entry = createEntryAdapter(activityLog.entries[0])
    const { activity } = await renderDetails([entry], { event: entry.trackKey })

    fireEvent.keyDown(screen.getByRole('dialog', { name: entry.title }), { key: 'Escape' })

    expect(activity.openEventKey()).toBeNull()
  })

  it('leaves Escape to the settings dialog open over it, and to a dialog that handled it', async () => {
    const entry = createEntryAdapter(activityLog.entries[0])
    const { activity, settings } = await renderDetails([entry], { event: entry.trackKey })
    const drawer = screen.getByRole('dialog', { name: entry.title })

    settings.dialogOpen.set(true)
    fireEvent.keyDown(drawer, { key: 'Escape' })
    expect(activity.openEventKey()).toBe(entry.trackKey)

    settings.dialogOpen.set(false)
    const handled = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
    handled.preventDefault()
    drawer.dispatchEvent(handled)
    expect(activity.openEventKey()).toBe(entry.trackKey)
  })

  it('joins an online meeting and links the description through the backend', async () => {
    const backend = new MockBackendTransport()
    const entry = createEntryAdapter({
      source: 'calendar',
      connection: 'default',
      id: 'planning',
      timestamp: '2026-11-17T09:00:00Z',
      title: 'Planning',
      durationMinutes: 30,
      meetingWeight: 'busy',
      description: 'Agenda: https://example.org/agenda\n\n<b>not markup</b>',
      descriptionBlocks: [
        {
          kind: 'paragraph',
          segments: [
            { kind: 'text', text: 'Agenda: ' },
            {
              kind: 'link',
              text: 'https://example.org/agenda',
              href: 'https://example.org/agenda',
            },
          ],
        },
        { kind: 'paragraph', segments: [{ kind: 'text', text: '<b>not markup</b>' }] },
      ],
      joinUrl: 'https://teams.microsoft.com/l/meetup-join/abc',
    })

    await renderDetails([entry], { event: entry.trackKey }, [provideMockBackend(backend)])

    const join = screen.getByRole('link', { name: /join meeting/i })
    expect(join.getAttribute('href')).toBe('https://teams.microsoft.com/l/meetup-join/abc')
    expect(join.getAttribute('rel')).toBe('noopener noreferrer')
    fireEvent.click(join)

    const description = screen.getByRole('region', { name: 'Description' })
    expect(description.querySelector('b')).toBeNull()
    expect(description.textContent).toContain('<b>not markup</b>')
    const link = screen.getByRole('link', { name: 'https://example.org/agenda' })
    fireEvent.click(link)

    expect(backend.openedUrls).toEqual([
      'https://teams.microsoft.com/l/meetup-join/abc',
      'https://example.org/agenda',
    ])
  })

  it('shows a description that is only an image', async () => {
    const entry = createEntryAdapter({
      source: 'calendar',
      connection: 'default',
      id: 'banner',
      timestamp: '2026-11-17T09:00:00Z',
      title: 'Kickoff',
      durationMinutes: 30,
      meetingWeight: 'busy',
      descriptionBlocks: [{ kind: 'image', src: 'https://example.org/banner.png' }],
    })

    await renderDetails([entry], { event: entry.trackKey })

    const description = screen.getByRole('region', { name: 'Description' })
    expect(description.querySelector('img')?.getAttribute('src')).toBe(
      'https://example.org/banner.png'
    )
  })

  it('names a Timeline run of autosaves by its entries, also when a link opens it', async () => {
    const autosave = (id: string, time: string): EntryUiAdapter =>
      createEntryAdapter({
        ...figmaEntries.edited,
        id: `FILEkey0001:version:${id}`,
        versionId: id,
        timestamp: `2026-11-17T${time}:00Z`,
        runStart: { kind: 'afterVersion', versionId: '20' },
      })
    const run = [autosave('12', '11:12'), autosave('11', '10:31')]
    await renderDetails(run, { events: run.map(entry => entry.trackKey) })

    const list = screen.getByRole('dialog', { name: '2 autosaves' })
    expect(within(list).getAllByRole('listitem')).toHaveLength(2)
  })

  describe('overlapping events', () => {
    const meeting = (title: string, joinUrl?: string): EntryUiAdapter =>
      createEntryAdapter({
        source: 'outlook',
        connection: 'default',
        id: title,
        timestamp: '2026-11-17T09:00:00Z',
        title,
        isOrganizer: false,
        durationMinutes: 30,
        meetingWeight: 'busy',
        description: `About ${title}`,
        descriptionBlocks: [
          { kind: 'paragraph', segments: [{ kind: 'text', text: `About ${title}` }] },
        ],
        joinUrl,
      })

    interface Group {
      readonly backend: MockBackendTransport
      readonly activity: FakeActivity
      readonly settle: () => Promise<void>
    }

    async function renderGroup(): Promise<Group> {
      const backend = new MockBackendTransport()
      const entries = [meeting('Sync', 'https://zoom.us/j/1'), meeting('Lunch'), meeting('Review')]
      const { activity, settle } = await renderDetails(
        entries,
        { events: entries.map(entry => entry.trackKey) },
        [provideMockBackend(backend)]
      )
      return { backend, activity, settle }
    }

    const dialog = (name: string | RegExp): HTMLElement => screen.getByRole('dialog', { name })
    const position = (): string | undefined =>
      screen.getByRole('status').textContent?.replace(/\s+/g, ' ').trim()

    it('opens as a list with one row per event and no details', async () => {
      await renderGroup()

      const list = dialog('3 overlapping events')
      const rows = within(list).getAllByRole('listitem')
      expect(rows.map(row => within(row).getByRole('button').textContent)).toEqual([
        expect.stringContaining('Sync'),
        expect.stringContaining('Lunch'),
        expect.stringContaining('Review'),
      ])
      expect(within(rows[0]).getByRole('button').textContent).toContain('Online meeting')
      expect(screen.queryByRole('link', { name: /join/i })).toBeNull()
      expect(screen.queryByRole('region', { name: 'Description' })).toBeNull()
    })

    it('opens a row into the same details as a single event, with its position', async () => {
      const { backend, settle } = await renderGroup()

      fireEvent.click(screen.getByRole('button', { name: /Sync/ }))
      await settle()

      const detail = dialog('Sync')
      expect(position()).toBe('1 of 3: Sync')
      expect(document.activeElement).toBe(within(detail).getByRole('heading', { name: 'Sync' }))
      expect(screen.getByRole('region', { name: 'Description' }).textContent).toContain(
        'About Sync'
      )
      fireEvent.click(screen.getByRole('link', { name: /join meeting/i }))
      expect(backend.openedUrls).toEqual(['https://zoom.us/j/1'])
    })

    it('steps through the group with the buttons and the arrow keys', async () => {
      const { settle } = await renderGroup()
      fireEvent.click(screen.getByRole('button', { name: /Lunch/ }))
      await settle()

      fireEvent.click(screen.getByRole('button', { name: 'Next event' }))
      await settle()
      expect(dialog('Review')).toBeTruthy()
      expect(position()).toBe('3 of 3: Review')
      expect(screen.getByRole('button', { name: 'Next event' }).getAttribute('aria-disabled')).toBe(
        'true'
      )

      const drawer = dialog('Review')
      fireEvent.keyDown(drawer, { key: 'ArrowUp' })
      await settle()
      fireEvent.keyDown(drawer, { key: 'ArrowUp' })
      await settle()
      expect(dialog('Sync')).toBeTruthy()
      expect(
        screen.getByRole('button', { name: 'Previous event' }).getAttribute('aria-disabled')
      ).toBe('true')
      // At the first event there is nothing to step to: the key is left alone.
      expect(fireEvent.keyDown(dialog('Sync'), { key: 'ArrowUp' })).toBe(true)
      expect(position()).toBe('1 of 3: Sync')

      fireEvent.keyDown(dialog('Sync'), { key: 'ArrowDown' })
      await settle()
      expect(position()).toBe('2 of 3: Lunch')
    })

    it('keeps focus on the stepper when it reaches the last event', async () => {
      const { settle } = await renderGroup()
      fireEvent.click(screen.getByRole('button', { name: /Lunch/ }))
      await settle()

      const next = screen.getByRole('button', { name: 'Next event' }) as HTMLButtonElement
      next.focus()
      fireEvent.click(next)
      await settle()

      expect(position()).toBe('3 of 3: Review')
      expect(next.disabled).toBe(false)
      expect(document.activeElement).toBe(next)
      fireEvent.click(next)
      await settle()
      expect(position()).toBe('3 of 3: Review')
    })

    it('closes on Escape when a click left focus on nothing', async () => {
      const { activity, settle } = await renderGroup()
      fireEvent.click(screen.getByRole('button', { name: /Review/ }))
      await settle()
      ;(document.activeElement as HTMLElement | null)?.blur()

      fireEvent.keyDown(document.body, { key: 'Escape' })

      expect(activity.openGroupKeys()).toEqual([])
    })

    it('goes back to the list and focuses the row it came from', async () => {
      const { settle } = await renderGroup()
      fireEvent.click(screen.getByRole('button', { name: /Lunch/ }))
      await settle()

      fireEvent.click(screen.getByRole('button', { name: '3 overlapping events' }))
      await settle()

      expect(dialog('3 overlapping events')).toBeTruthy()
      expect(document.activeElement).toBe(screen.getByRole('button', { name: /Lunch/ }))
    })

    it('focuses the details title when the open event leaves the group', async () => {
      const { activity, settle } = await renderGroup()
      fireEvent.click(screen.getByRole('button', { name: /Lunch/ }))
      await settle()

      screen.getByRole('button', { name: 'Next event' }).focus()
      // The stepper goes with the group position.
      activity.openGroupKeys.update(keys => keys.filter(key => key !== activity.openEventKey()))
      await settle()

      expect(document.activeElement).toBe(screen.getByRole('heading', { name: 'Lunch' }))
    })

    it('closes from the details on Escape', async () => {
      const { activity, settle } = await renderGroup()
      fireEvent.click(screen.getByRole('button', { name: /Review/ }))
      await settle()

      fireEvent.keyDown(dialog('Review'), { key: 'Escape' })

      expect(activity.openGroupKeys()).toEqual([])
      expect(activity.openEventKey()).toBeNull()
    })
  })

  it('shows a merge request’s stack below its fields, and no section for an entry without one', async () => {
    const backend = new MockBackendTransport()
    const url = 'https://gitlab.example.org/group/app/-/merge_requests/12'
    const mergeRequest = createEntryAdapter({
      source: 'gitlab',
      connection: 'work',
      id: 'opened-12',
      type: 'opened',
      timestamp: '2026-11-17T09:00:00Z',
      title: 'Stack the parser',
      targetType: 'MergeRequest',
      mrIid: 12,
      changeStack: {
        current: { number: 12, title: 'Stack the parser', webUrl: url },
        below: [
          {
            number: 11,
            title: 'Groundwork',
            webUrl: 'https://gitlab.example.org/group/app/-/merge_requests/11',
          },
        ],
        bottom: { kind: 'reached', branch: 'main' },
        above: { changes: [], end: { kind: 'complete' } },
      },
    })
    const plain = createEntryAdapter(activityLog.entries[0])
    const { activity, settle } = await renderDetails(
      [mergeRequest, plain],
      { event: mergeRequest.trackKey },
      [provideMockBackend(backend)]
    )

    const link = screen.getByRole('link', { name: 'Open merge request' })
    expect(link.getAttribute('href')).toBe(url)
    fireEvent.click(link)
    expect(backend.openedUrls).toEqual([url])
    const stack = screen.getByRole('region', { name: 'Stack' })
    expect(within(stack).getByRole('link', { name: '!11 Groundwork' })).toBeTruthy()
    // Below the fields, before what follows them.
    const fields = document.querySelector('.flyout-fields')
    expect(fields?.compareDocumentPosition(stack) ?? 0).toBe(Node.DOCUMENT_POSITION_FOLLOWING)

    activity.openEventKey.set(plain.trackKey)
    await settle()
    expect(screen.queryByRole('region', { name: 'Stack' })).toBeNull()
    expect(screen.queryByRole('link', { name: 'Open merge request' })).toBeNull()
  })

  it('opens a GitHub pull request using its supplied URL', async () => {
    const backend = new MockBackendTransport()
    const entry = createEntryAdapter(githubPullRequestEntry)
    await renderDetails([entry], { event: entry.trackKey }, [provideMockBackend(backend)])

    const link = screen.getByRole('link', { name: 'Open pull request' })
    expect(link.getAttribute('href')).toBe(githubPullRequestEntry.target.webUrl)
    expect(link.getAttribute('target')).toBe('_blank')
    expect(link.getAttribute('rel')).toBe('noopener noreferrer')
    fireEvent.click(link)
    expect(backend.openedUrls).toEqual([githubPullRequestEntry.target.webUrl])
  })

  it('renders a GitHub stack with pull request references and source links', async () => {
    const backend = new MockBackendTransport()
    const url = 'https://github.com/acme/widgets/pull/11'
    const entry = createEntryAdapter({
      ...githubPullRequestEntry,
      target: {
        ...githubPullRequestEntry.target,
        changeStack: {
          current: { number: githubPullRequestEntry.target.number, title: 'Add widget' },
          below: [{ number: 11, title: 'Groundwork', webUrl: url }],
          bottom: { kind: 'reached', branch: 'main' },
          above: { changes: [], end: { kind: 'complete' } },
        },
      },
    })
    await renderDetails([entry], { event: entry.trackKey }, [provideMockBackend(backend)])

    const stack = screen.getByRole('region', { name: 'Stack' })
    const parent = within(stack).getByRole('link', { name: '#11 Groundwork' })
    expect(parent.getAttribute('href')).toBe(url)
    fireEvent.click(parent)
    expect(backend.openedUrls).toEqual([url])
  })

  it('opens a GitHub issue using its supplied URL', async () => {
    const backend = new MockBackendTransport()
    const url = 'https://github.com/acme/widgets/issues/7'
    const entry = createEntryAdapter({
      ...githubPullRequestEntry,
      id: 'I_example',
      target: { kind: 'issue', number: 7, title: 'Fix widget', webUrl: url },
    })
    await renderDetails([entry], { event: entry.trackKey }, [provideMockBackend(backend)])

    const link = screen.getByRole('link', { name: 'Open issue' })
    expect(link.getAttribute('href')).toBe(url)
    fireEvent.click(link)
    expect(backend.openedUrls).toEqual([url])
  })

  it('opens the pull request from a GitHub review', async () => {
    const backend = new MockBackendTransport()
    const {
      target: { number, title, webUrl },
      ...opened
    } = githubPullRequestEntry
    const entry = createEntryAdapter({
      ...opened,
      id: 'PRR_example',
      type: 'reviewed',
      state: 'approved',
      pullRequest: { number, title, webUrl },
    })
    await renderDetails([entry], { event: entry.trackKey }, [provideMockBackend(backend)])

    const link = screen.getByRole('link', { name: 'Open pull request' })
    expect(link.getAttribute('href')).toBe(webUrl)
    fireEvent.click(link)
    expect(backend.openedUrls).toEqual([webUrl])
  })

  it('shows no external link for a GitHub issue without a URL', async () => {
    const entry = createEntryAdapter({
      ...githubPullRequestEntry,
      id: 'I_example',
      target: { kind: 'issue', number: 7, title: 'Fix widget' },
    })
    await renderDetails([entry], { event: entry.trackKey })

    expect(screen.queryByRole('link')).toBeNull()
  })

  it('shows no meeting block for an entry without description or join link', async () => {
    const entry = createEntryAdapter(activityLog.entries[0])
    await renderDetails([entry], { event: entry.trackKey })

    expect(screen.queryByRole('link', { name: /join meeting/i })).toBeNull()
    expect(screen.queryByRole('region', { name: 'Description' })).toBeNull()
  })

  describe('a linked event that is not loaded', () => {
    it('shows a loading state while the log is still coming in', async () => {
      const { activity, settle } = await renderDetails([], { event: 'git/work/1' })
      activity.isLoading.set(true)
      await settle()

      expect(screen.getByRole('dialog', { name: 'Loading the event' })).toBeTruthy()
    })

    it('says so once the collection is in without it, and closes from there', async () => {
      const { activity } = await renderDetails([], { event: 'git/work/1' })

      const dialog = screen.getByRole('dialog', { name: 'Event not found' })
      expect(
        within(dialog).getByRole('heading', { name: 'This event is not in the collected range' })
      ).toBeTruthy()
      fireEvent.click(within(dialog).getByRole('button', { name: 'Close event details' }))
      expect(activity.openEventKey()).toBeNull()
    })
  })
})
