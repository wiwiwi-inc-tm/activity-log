import { describe, expect, it } from 'vitest'
import type { ProviderFixAction } from '../../generated/activity'
import {
  activityLog,
  collectingLog,
  incompleteLog,
  MockBackendTransport,
} from '../../testing/activity-fixtures'
import { decodeRuntimeMessage, isCollectAnswer } from './runtime-message'

const { activity, providers } = new MockBackendTransport().runtimeState()
const running = { ...activity, state: { kind: 'running', log: collectingLog } }
const ready = { ...activity, state: { kind: 'ready', log: activityLog } }
const withLog = (log: object): object => ({ ...activity, state: { kind: 'ready', log } })
const withList = (list: unknown): object => ({
  ...providers,
  providers: { currentOs: 'linux', secretStore: { store: 'os', state: 'ready' }, providers: list },
})
const withoutRecheckable = (): object => {
  const provider: Record<string, unknown> = { ...providers.providers.providers[0] }
  delete provider['recheckable']
  return provider
}

describe('decodeRuntimeMessage', () => {
  it('takes the messages the host sends', () => {
    expect(decodeRuntimeMessage('state', { activity, providers })).not.toBeNull()
    expect(decodeRuntimeMessage('activity', running)).toEqual({
      event: 'activity',
      payload: running,
    })
    expect(decodeRuntimeMessage('activity', ready)).not.toBeNull()
    expect(decodeRuntimeMessage('providers', providers)).not.toBeNull()
  })

  it.each([
    ['a null provider', [null]],
    ['a provider that is no object', ['git']],
    [
      'a provider without its connection',
      [{ ...providers.providers.providers[0], connection: null }],
    ],
    ['a provider without usable', [{ ...providers.providers.providers[0], usable: 'yes' }]],
    [
      'a recheckable that is no boolean',
      [{ ...providers.providers.providers[0], recheckable: 'false' }],
    ],
    ['a provider without recheckable', [withoutRecheckable()]],
  ])('refuses providers with %s', (_name, list) => {
    expect(decodeRuntimeMessage('providers', withList(list))).toBeNull()
    expect(decodeRuntimeMessage('state', { activity, providers: withList(list) })).toBeNull()
  })

  it.each([
    { kind: 'local', target: { kind: 'systemSettings', pane: 'automation' } },
    { kind: 'local', target: { kind: 'systemSettings', pane: 'filesAndFolders' } },
    { kind: 'local', target: { kind: 'openApp', app: 'outlook' } },
    {
      kind: 'web',
      action: {
        kind: 'createToken',
        url: 'https://example.org/tokens/new',
        instructions: 'Select read access.',
        classicUrl: 'https://example.org/classic-tokens/new',
      },
    },
    {
      kind: 'web',
      action: {
        kind: 'feedHelp',
        guides: [{ service: 'iCloud', label: 'iCloud', instructions: 'Share the calendar.' }],
        recovery: 'Check the sharing settings.',
      },
    },
  ] satisfies ProviderFixAction[])('reads a valid provider recovery action', fixAction => {
    const update = withList([{ ...providers.providers.providers[0], fixAction }])
    expect(decodeRuntimeMessage('providers', update)).toEqual({
      event: 'providers',
      payload: update,
    })
    expect(decodeRuntimeMessage('state', { activity, providers: update })).not.toBeNull()
  })

  it.each([
    ['null', null],
    ['unknown provider action', { kind: 'follow' }],
    ['unknown web action', { kind: 'web', action: { kind: 'follow' } }],
    ['unknown local target', { kind: 'local', target: { kind: 'openFile' } }],
    ['unknown app', { kind: 'local', target: { kind: 'openApp', app: 'calendar' } }],
    ['unknown pane', { kind: 'local', target: { kind: 'systemSettings', pane: 'privacy' } }],
    [
      'invalid token URL',
      {
        kind: 'web',
        action: { kind: 'createToken', url: 'file:///example', instructions: 'Read access' },
      },
    ],
    [
      'invalid classic URL',
      {
        kind: 'web',
        action: {
          kind: 'createToken',
          url: 'https://example.org',
          instructions: 'Read access',
          classicUrl: 1,
        },
      },
    ],
    [
      'missing instructions',
      { kind: 'web', action: { kind: 'createToken', url: 'https://example.org' } },
    ],
    [
      'invalid service',
      {
        kind: 'web',
        action: {
          kind: 'feedHelp',
          guides: [{ service: 'unknown', label: 'Unknown', instructions: 'Share the calendar.' }],
        },
      },
    ],
    [
      'invalid guide URL',
      {
        kind: 'web',
        action: {
          kind: 'feedHelp',
          guides: [
            {
              service: 'fastmail',
              label: 'Fastmail',
              instructions: 'Share the calendar.',
              url: 'relative',
            },
          ],
        },
      },
    ],
    [
      'invalid recovery text',
      { kind: 'web', action: { kind: 'feedHelp', guides: [], recovery: true } },
    ],
  ])('refuses a provider recovery action with %s', (_name, fixAction) => {
    const update = withList([{ ...providers.providers.providers[0], fixAction }])
    expect(decodeRuntimeMessage('providers', update)).toBeNull()
    expect(decodeRuntimeMessage('state', { activity, providers: update })).toBeNull()
  })

  it.each([
    ['no secret store', undefined],
    ['a store of no known kind', { store: 'keychain' }],
    ['the OS store in no known state', { store: 'os', state: 'locked' }],
    ['the key file for no known reason', { store: 'file', why: 'osStore' }],
    ['no store for no known reason', { store: 'unavailable', why: 'forced' }],
  ])('refuses providers with %s', (_name, secretStore) => {
    const withStore = { ...providers, providers: { ...providers.providers, secretStore } }
    expect(decodeRuntimeMessage('providers', withStore)).toBeNull()
  })

  it.each([
    ['connections that are no list', { ...activityLog.summary, connections: {} }],
    ['a count that is no object', { ...activityLog.summary, connections: [null] }],
    ['a count without its connection', { ...activityLog.summary, connections: [{ count: 1 }] }],
  ])('refuses a summary with %s', (_name, summary) => {
    expect(decodeRuntimeMessage('activity', withLog({ ...activityLog, summary }))).toBeNull()
  })

  it.each([
    ['no list', {}],
    ['an item that is no connection', [{ source: 'jira' }]],
  ])('refuses pending connections that are %s', (_name, pending) => {
    const meta = { ...activityLog.meta, pending }
    expect(decodeRuntimeMessage('activity', withLog({ ...activityLog, meta }))).toBeNull()
  })

  describe('incomplete activity', () => {
    const { epoch, authority, revision } = activity
    const stamp = { epoch, authority, revision }
    const connection = { source: 'git', name: 'default' }
    const item = { connection, reasons: ['unreadable'] }

    it.each([activityLog, incompleteLog, collectingLog])(
      'accepts the same log in commands and events',
      log => {
        expect(isCollectAnswer({ stamp, kind: 'running', ...log })).toBe(true)
        expect(isCollectAnswer({ stamp, kind: 'ready', ...log })).toBe(true)
        expect(decodeRuntimeMessage('activity', withLog(log))).not.toBeNull()
        expect(decodeRuntimeMessage('state', { activity: withLog(log), providers })).not.toBeNull()
      }
    )

    it.each([
      ['null', null],
      ['a single object', item],
      ['a null item', [null]],
      ['a missing connection', [{ reasons: ['partialResponse'] }]],
      ['an unknown source', [{ ...item, connection: { source: 'later', name: 'test' } }]],
      ['a blank name', [{ ...item, connection: { ...connection, name: '' } }]],
      ['a repeated connection', [item, item]],
      ['missing reasons', [{ connection }]],
      ['no reasons', [{ connection, reasons: [] }]],
      ['a single string', [{ connection, reasons: 'sourceLimit' }]],
      ['an unknown reason', [{ connection, reasons: ['sourceLimit', 'later'] }]],
      ['a repeated reason', [{ connection, reasons: ['unreadable', 'unreadable'] }]],
    ])('refuses %s across commands, pairs and activity updates', (_name, incomplete) => {
      const log = { ...activityLog, meta: { ...activityLog.meta, incomplete } }
      expect(isCollectAnswer({ stamp, kind: 'running', ...log })).toBe(false)
      expect(isCollectAnswer({ stamp, kind: 'ready', ...log })).toBe(false)
      expect(decodeRuntimeMessage('activity', withLog(log))).toBeNull()
      expect(decodeRuntimeMessage('state', { activity: withLog(log), providers })).toBeNull()
    })

    it('keeps a failed Collect answer distinct from a log', () => {
      const { start, end } = activityLog.meta
      const failed = { stamp, kind: 'failed', start, end, error: 'Collection failed' }
      expect(isCollectAnswer(failed)).toBe(true)
      expect(isCollectAnswer({ ...failed, error: null })).toBe(false)
      expect(isCollectAnswer({ ...failed, stamp: null })).toBe(false)
      expect(isCollectAnswer({ ...failed, kind: 'ready' })).toBe(false)
    })
  })

  it('refuses a connection of a source this dashboard does not know', () => {
    const later = { source: 'later', name: 'default' }
    const [first] = providers.providers.providers
    const summary = { ...activityLog.summary, connections: [{ connection: later, count: 1 }] }
    const meta = { ...activityLog.meta, pending: [later] }

    expect(
      decodeRuntimeMessage('providers', withList([{ ...first, connection: later }]))
    ).toBeNull()
    expect(decodeRuntimeMessage('activity', withLog({ ...activityLog, summary }))).toBeNull()
    expect(decodeRuntimeMessage('activity', withLog({ ...activityLog, meta }))).toBeNull()
  })

  describe('a Git entry', () => {
    const commit = {
      source: 'git',
      connection: 'default',
      id: 'abc',
      timestamp: '2026-03-10T10:00:00Z',
      repo: 'api',
      author: 'me@example.com',
      hash: 'abc',
      message: 'Fix',
    }
    const stash = {
      source: 'git',
      connection: 'default',
      id: 'def',
      timestamp: '2026-03-10T11:00:00Z',
      repo: 'api',
      author: 'me@example.com',
      type: 'stashed',
      base: 'abc',
    }
    const withEntry = (entry: object): object => withLog({ ...activityLog, entries: [entry] })

    it.each([
      ['a commit', { ...commit, type: 'committed' }],
      ['a commit from a server before Git entries had a type', commit],
      ['a stash', { ...stash, message: 'On main: WIP' }],
      ['a stash without a subject', stash],
    ])('takes %s', (_name, entry) => {
      expect(decodeRuntimeMessage('activity', withEntry(entry))).not.toBeNull()
    })

    it.each([
      ['of a kind this dashboard does not know', { ...commit, type: 'future' }],
      ['whose kind is null', { ...commit, type: null }],
      ['of a stash without its base', { ...stash, message: 'On main: WIP', base: undefined }],
      ['of a stash whose subject is no text', { ...stash, message: 7 }],
      ['of a commit without its hash', { ...commit, type: 'committed', hash: undefined }],
    ])('refuses one %s', (_name, entry) => {
      expect(decodeRuntimeMessage('activity', withEntry(entry))).toBeNull()
      expect(decodeRuntimeMessage('state', { activity: withEntry(entry), providers })).toBeNull()
    })
  })
})
