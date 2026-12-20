import { TestBed } from '@angular/core/testing'
import { Router } from '@angular/router'
import { afterEach, describe, expect, it, vi, type MockInstance } from 'vitest'
import { provideAppRouter } from '../../app.routes'
import type { GitEntry, RelatedResponse } from '../../generated/activity'
import { ActivityDataService } from '../../services/activity-data.service'
import { ActivitySelection } from '../../services/activity-selection.service'
import { ActivityViewStateService } from '../../services/activity-view-state.service'
import { ActivityBackendClient } from '../../services/backend/backend-client'
import { RuntimeEnvironmentService } from '../../services/backend/runtime-environment.service'
import {
  activityLog,
  MockBackendTransport,
  provideMockBackend,
} from '../../testing/activity-fixtures'
import { SmartSuggestions } from '../../services/smart-suggestions.service'
import { TimelineFind } from './timeline-find.service'

function heldReply(): {
  promise: Promise<RelatedResponse>
  resolve: (value: RelatedResponse) => void
} {
  let resolve!: (value: RelatedResponse) => void
  const promise = new Promise<RelatedResponse>(done => (resolve = done))
  return { promise, resolve }
}

async function setup(
  titles?: string[],
  installed = true
): Promise<{
  find: TimelineFind
  run: (query: string) => void
  related: MockInstance<ActivityBackendClient['findRelated']>
  data: ActivityDataService
  backend: MockBackendTransport
  view: ActivityViewStateService
}> {
  const backend = new MockBackendTransport()
  backend.activityResponses = []
  if (titles) {
    const entries = titles.map((message, index): GitEntry => ({
      source: 'git',
      connection: 'default',
      id: String(index),
      type: 'committed',
      timestamp: '2026-05-18T08:00:00Z',
      hash: String(index),
      message,
      author: 'Laya',
      repo: 'web',
    }))
    backend.activityResponse = { ...activityLog, entries }
  }
  TestBed.configureTestingModule({
    providers: [
      TimelineFind,
      provideMockBackend(backend),
      provideAppRouter(),
      { provide: RuntimeEnvironmentService, useValue: { isTauri: (): boolean => true } },
    ],
  })
  const data = TestBed.inject(ActivityDataService)
  await data.initLoad()
  await TestBed.inject(Router).navigateByUrl('/timeline')
  const related = vi
    .spyOn(TestBed.inject(ActivityBackendClient), 'findRelated')
    .mockResolvedValue({ indices: [] })
  vi.spyOn(TestBed.inject(ActivityBackendClient), 'smartSuggestionsEnabled').mockResolvedValue(
    installed
  )
  vi.spyOn(TestBed.inject(ActivityBackendClient), 'setSmartSuggestions').mockImplementation(
    async on => on
  )
  const find = TestBed.inject(TimelineFind)
  await Promise.resolve()
  const run = (query: string): void => {
    find.edit(query)
    find.submit()
    TestBed.tick()
  }
  return { find, run, related, data, backend, view: TestBed.inject(ActivityViewStateService) }
}

describe('Timeline Find', () => {
  afterEach(() => vi.useRealTimers())

  it('starts direct only, keeps direct rows and rejects late suggestions after removal', async () => {
    const { run, related, find } = await setup(['Login', 'Sign in'], false)
    const smart = TestBed.inject(SmartSuggestions)
    run('Laya')
    expect(find.hits()).toHaveLength(2)
    run('missing')
    expect(find.hits()).toHaveLength(0)
    run('Login')
    expect(find.hits().map(row => row.title)).toEqual(['Login'])
    expect(related).not.toHaveBeenCalled()
    const reply = heldReply()
    related.mockReturnValueOnce(reply.promise)
    await smart.change(true)
    TestBed.tick()
    expect(related).toHaveBeenCalledOnce()
    await smart.change(false)
    expect(find.hits().map(row => row.title)).toEqual(['Login'])
    reply.resolve({ indices: [0] })
    await vi.waitFor(() => expect(find.busy()).toBe(false))
    expect(find.hits().map(row => row.title)).toEqual(['Login'])
    run('Login on 18 May')
    expect(find.hits().map(row => row.title)).toEqual(['Login'])
    expect(related).toHaveBeenCalledOnce()
  })

  it('removes already displayed related results while keeping the direct match', async () => {
    const { run, related, find } = await setup(['Login', 'Sign in'])
    related.mockResolvedValue({ indices: [0] })
    run('Login')
    await vi.waitFor(() => expect(find.hits()).toHaveLength(2))
    await TestBed.inject(SmartSuggestions).change(false)
    expect(find.hits().map(row => row.title)).toEqual(['Login'])
  })

  it.each([255, 256, 257])('keeps global ordering across %i titles', async count => {
    const titles = Array.from({ length: count }, (_, i) => 'Task ' + i)
    const { run, related, find } = await setup(titles)
    related.mockImplementation(async ({ titles }) => ({
      indices: titles
        .map((_, i) => i)
        .sort((a, b) => Number(titles[b].slice(5)) - Number(titles[a].slice(5)))
        .slice(0, 5),
    }))
    run('query')
    await vi.waitFor(() => expect(find.results()?.kind).toBe('done'))
    expect(find.hits().map(row => row.title)).toEqual(titles.slice(-5).reverse())
    expect(related).toHaveBeenCalledTimes(Math.ceil(count / 256))
  })

  it('uses the model decision, even for an unfamiliar phrase, and keeps the selected sources', async () => {
    const { find, run, related } = await setup()
    run('What did I work on?')
    await vi.waitFor(() =>
      expect(find.results()).toEqual({
        kind: 'done',
        direct: [],
        ambiguousPrefix: false,
        related: [],
      })
    )
    related.mockResolvedValue({ intent: 'overview' })
    run('Bring me up to speed')
    await vi.waitFor(() =>
      expect(find.results()).toMatchObject({
        kind: 'done',
        intent: 'overview',
        direct: [{ title: 'Improve dashboard' }, { source: 'jira' }],
      })
    )
    TestBed.inject(ActivitySelection).isolateConnection('git/default')
    run('Recap my day')
    await vi.waitFor(() => expect(find.results()?.direct.map(row => row.source)).toEqual(['git']))
  })

  it('scopes direct, semantic and overview results to the requested local day before ranking', async () => {
    const { find, run, related, data, backend } = await setup()
    const [git, jira] = activityLog.entries
    backend.activityResponse = {
      ...activityLog,
      meta: {
        ...activityLog.meta,
        start: new Date(2026, 10, 20).toISOString(),
        end: new Date(2026, 11, 15).toISOString(),
      },
      entries: [
        { ...git, timestamp: new Date(2026, 11, 14, 10).toISOString() },
        { ...jira, timestamp: new Date(2026, 10, 20, 11).toISOString() },
      ],
    }
    backend.publish()
    await vi.waitFor(() =>
      expect(data.allEntries()[0].timestamp).toBe(new Date(2026, 11, 14, 10).toISOString())
    )
    related.mockResolvedValue({ intent: 'overview' })
    run('What kept me busy at 14 dec? ')
    await vi.waitFor(() => expect(find.groups().map(group => group.date)).toEqual(['2026-12-14']))
    expect(related).toHaveBeenLastCalledWith({
      query: 'What kept me busy',
      titles: ['Improve dashboard'],
    })
    run('What kept me busy 20 november?')
    await vi.waitFor(() => expect(find.groups().map(group => group.date)).toEqual(['2026-11-20']))
    expect(related).toHaveBeenLastCalledWith({
      query: 'What kept me busy',
      titles: ['Fix timeline'],
    })
    related.mockResolvedValue({ indices: [0] })
    run('dashboard on 20 Nov')
    await vi.waitFor(() =>
      expect(find.results()).toMatchObject({
        kind: 'done',
        direct: [],
        related: [{ source: 'jira' }],
      })
    )
    expect(find.groups().map(group => group.date)).toEqual(['2026-11-20'])
    run('14 Dec')
    expect(find.hits().map(hit => hit.source)).toEqual(['git'])
    run('What kept me busy on 19 November?')
    expect(find.groups()).toEqual([])
    run('What kept me busy on 31 November?')
    expect(find.groups()).toEqual([])
    expect(related).toHaveBeenCalledTimes(3)
  })

  it('keeps literal matches ahead of a greeting and does not send names for person queries', async () => {
    const { find, run, related } = await setup(['Hello world', 'Fix login'])
    related.mockResolvedValue({ intent: 'greeting' })
    run('Hello')
    await vi.waitFor(() =>
      expect(find.results()).toMatchObject({ kind: 'done', direct: [{ title: 'Hello world' }] })
    )
    expect(find.results()).not.toHaveProperty('intent')
    related.mockResolvedValue({ intent: 'person' })
    run('Conversations with Laya')
    await vi.waitFor(() => expect(find.results()?.direct).toHaveLength(2))
    expect(related).toHaveBeenLastCalledWith({
      query: 'Conversations with Laya',
      titles: ['Hello world', 'Fix login'],
    })
  })

  it('classifies even without titles', async () => {
    const { find, run, related } = await setup([' '])
    related.mockResolvedValue({ intent: 'greeting' })
    run('Hi')
    await vi.waitFor(() =>
      expect(find.results()).toMatchObject({ kind: 'done', intent: 'greeting', direct: [] })
    )
    expect(related).toHaveBeenCalledWith({ query: 'Hi', titles: [] })
  })

  it('stops after the first batch and ignores an obsolete classifier reply', async () => {
    const { find, run, related } = await setup(Array.from({ length: 300 }, (_, i) => 'Task ' + i))
    const delayed = heldReply()
    related.mockReturnValueOnce(delayed.promise).mockResolvedValue({ intent: 'overview' })
    run('First')
    run('Next')
    delayed.resolve({ intent: 'greeting' })
    await vi.waitFor(() =>
      expect(find.results()).toMatchObject({ kind: 'done', intent: 'overview' })
    )
    expect(find.results()?.direct).toHaveLength(5)
    expect(related).toHaveBeenCalledTimes(2)
  })

  it('coalesces edits, cancels dismissed and cleared attempts, and flushes once', async () => {
    const { find, related, run } = await setup()
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    find.edit('lo')
    find.edit('login')
    await vi.advanceTimersByTimeAsync(179)
    expect(find.results()).toBeNull()
    await vi.advanceTimersByTimeAsync(1)
    TestBed.tick()
    expect(related).toHaveBeenCalledTimes(1)
    find.edit('again')
    find.dismiss()
    await vi.advanceTimersByTimeAsync(180)
    expect(find.active()).toBe(false)
    run('once')
    find.submit()
    await vi.advanceTimersByTimeAsync(180)
    TestBed.tick()
    expect(related).toHaveBeenCalledTimes(2)
    find.edit('')
    expect(find.active()).toBe(false)
  })

  it('keeps one invocation across A → B → A and never publishes an older reply', async () => {
    const { find, run, related } = await setup()
    const first = heldReply()
    related.mockReturnValueOnce(first.promise)
    run('login')
    run('checkout')
    run('login')
    expect(related).toHaveBeenCalledTimes(1)
    first.resolve({ indices: [0] })
    await vi.waitFor(() => expect(related).toHaveBeenCalledTimes(2))
    expect(related.mock.calls.map(([r]) => r.query)).toEqual(['login', 'login'])
    expect(find.results()).toMatchObject({ kind: 'done', related: [] })
  })

  it('keeps direct hits through timeout and waits for the invoke to settle before retry', async () => {
    const { find, run, related } = await setup()
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const first = heldReply()
    related.mockReturnValueOnce(first.promise)
    run('dashboard')
    await vi.advanceTimersByTimeAsync(3000)
    expect(find.results()).toMatchObject({ kind: 'unavailable', direct: [{ source: 'git' }] })
    find.submit()
    expect(related).toHaveBeenCalledTimes(1)
    first.resolve({ indices: [0] })
    await vi.advanceTimersByTimeAsync(0)
    expect(find.busy()).toBe(false)
    expect(find.results()?.kind).toBe('unavailable')
    find.submit()
    TestBed.tick()
    await vi.advanceTimersByTimeAsync(0)
    expect(related).toHaveBeenCalledTimes(2)
    expect(find.results()).toMatchObject({ kind: 'done', related: [] })
  })

  it('bounds UTF-8 titles and carries only earlier winners in rank order across batches', async () => {
    const titles = Array.from({ length: 257 }, (_, i) => 'Task ' + i)
    titles[0] = 'ä'.repeat(255) + '😀'
    const { find, run, related } = await setup(titles)
    related
      .mockResolvedValueOnce({ indices: [3, 0, 1, 2, 4] })
      .mockResolvedValueOnce({ indices: [5, 0] })
    run('sign in')
    await vi.waitFor(() => expect(find.results()?.kind).toBe('done'))
    expect(related).toHaveBeenCalledTimes(2)
    expect(related.mock.calls[0][0].titles).toHaveLength(256)
    expect(related.mock.calls[1][0].titles).toEqual([
      'Task 3',
      'ä'.repeat(255),
      'Task 1',
      'Task 2',
      'Task 4',
      'Task 256',
    ])
    expect(find.results()).toMatchObject({ related: [{ title: 'Task 256' }, { title: 'Task 3' }] })
  })

  it('does not send standalone IDs, five direct matches or oversized queries', async () => {
    const { run, related, find } = await setup(Array(6).fill('Login'))
    run('PAY-42')
    run('login')
    expect(find.results()?.direct).toHaveLength(5)
    run('ä'.repeat(257))
    expect(find.results()?.kind).toBe('tooLong')
    expect(related).not.toHaveBeenCalled()
  })

  it('keeps the active search when a provider update leaves visibility unchanged', async () => {
    const { find, run, related, data, backend } = await setup()
    const reply = heldReply()
    related.mockReturnValueOnce(reply.promise)
    run('dashboard')
    const pending = find.results()
    backend.providersResponse = {
      ...backend.providersResponse,
      providers: backend.providersResponse.providers.map(p => ({ ...p, label: 'New label' })),
    }
    backend.publish()
    await vi.waitFor(() => expect(data.providerInfo()[0].label).toBe('New label'))
    expect(find.results()).toBe(pending)
    reply.resolve({ indices: [0] })
    await vi.waitFor(() => expect(find.results()?.kind).toBe('done'))
    expect(related).toHaveBeenCalledTimes(1)
  })

  it('reranks new activity in the same scope without reviving dismissed results', async () => {
    const { find, run, data, backend } = await setup(['Original'])
    run('dashboard')
    await vi.waitFor(() => expect(find.results()?.kind).toBe('done'))
    expect(find.results()?.direct).toEqual([])
    backend.activityResponse = activityLog
    backend.publish()
    await vi.waitFor(() => expect(find.results()?.direct[0]?.title).toBe('Improve dashboard'))
    find.dismiss()
    backend.activityResponse = { ...activityLog, entries: [] }
    backend.publish()
    await vi.waitFor(() => expect(data.allEntries()).toHaveLength(0))
    expect(find.active()).toBe(false)
  })

  it('keeps the debounce when activity arrives and ranks the latest snapshot once', async () => {
    const { find, related, data, backend } = await setup(['Original'])
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    find.edit('dashboard')
    backend.activityResponse = activityLog
    backend.publish()
    await vi.advanceTimersByTimeAsync(179)
    expect(data.allEntries()).toEqual(activityLog.entries)
    expect(find.results()).toBeNull()
    await vi.advanceTimersByTimeAsync(1)
    TestBed.tick()
    expect(find.results()?.direct[0]?.title).toBe('Improve dashboard')
    expect(related).toHaveBeenCalledTimes(1)
  })

  it('skips Unicode whitespace that would invalidate the whole native batch', async () => {
    const { run, related } = await setup(['\u0085', 'Visible title'])
    run('\u0085')
    expect(related).not.toHaveBeenCalled()
    run('login')
    expect(related).toHaveBeenCalledWith({ query: 'login', titles: ['Visible title'] })
  })

  it.each(['authority', 'refresh', 'source', 'date', 'view'])(
    'discards hits before a late reply on %s change',
    async change => {
      const { find, run, related, data, backend, view } = await setup()
      const reply = heldReply()
      related.mockReturnValueOnce(reply.promise)
      run('dashboard')
      const hit = find.results()!.direct[0]
      switch (change) {
        case 'authority':
          backend.authority = '2'
          backend.providersResponse = {
            ...backend.providersResponse,
            providers: backend.providersResponse.providers.map(p => ({ ...p, label: 'New owner' })),
          }
          backend.publish()
          await vi.waitFor(() => expect(data.activitySnapshot()?.authority).toBe('2'))
          break
        case 'refresh':
          await data.forceCollectShownRange()
          break
        case 'source':
          TestBed.inject(ActivitySelection).toggleConnection('git/default')
          break
        case 'date':
          await view.setDateTo('2026-05-17')
          break
        case 'view':
          await view.setView('week')
          break
      }
      expect(find.results()).toBeNull()
      reply.resolve({ indices: [0] })
      await vi.waitFor(() => expect(find.busy()).toBe(false))
      await find.open(hit)
      expect(view.openEventKey()).toBeNull()
      expect(find.results()).toBeNull()
    }
  )
})
