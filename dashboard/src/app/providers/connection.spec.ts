import { describe, expect, it } from 'vitest'
import type { GitEntry } from '../generated/activity'
import { decodeRuntimeMessage } from '../services/backend/runtime-message'
import { connectionKey, entryConnectionKeys, parseConnectionKey, parseEntryKey } from './connection'

const commit = {
  source: 'git',
  connection: 'wsl-nixos',
  id: 'abc123',
  timestamp: '2026-05-18T09:00:00Z',
  repo: 'api',
  type: 'committed',
  hash: 'abc',
  message: 'Fix',
  author: 'me@example.com',
  branch: 'main',
} satisfies GitEntry

describe('connection keys', () => {
  it('joins kind and name', () => {
    expect(connectionKey({ source: 'gitlab', name: 'oss' })).toBe('gitlab/oss')
  })

  it('parses a key back only for a known kind and a name', () => {
    expect(parseConnectionKey('gitlab/oss')).toBe('gitlab/oss')
    expect(parseConnectionKey('git/wsl/nixos')).toBe('git/wsl/nixos')
    expect(parseConnectionKey('teams/me')).toBeNull()
    expect(parseConnectionKey('jira/')).toBeNull()
    expect(parseConnectionKey('jira')).toBeNull()
  })

  it('parses an entry key: a known kind, a connection name and an id that may hold slashes', () => {
    expect(parseEntryKey('git/wsl-nixos/1f3a')).toBe('git/wsl-nixos/1f3a')
    expect(parseEntryKey('calendar/team/uid/1@x.org')).toBe('calendar/team/uid/1@x.org')
    expect(parseEntryKey('teams/me/1')).toBeNull()
    expect(parseEntryKey('git/work')).toBeNull()
    expect(parseEntryKey('git/work/')).toBeNull()
    expect(parseEntryKey('git//1')).toBeNull()
  })

  it('names the merged GitLab push of a commit too', () => {
    expect(entryConnectionKeys(commit)).toEqual(['git/wsl-nixos'])
    expect(
      entryConnectionKeys({
        ...commit,
        gitlabEvent: {
          source: 'gitlab',
          connection: 'work',
          id: '4711',
          type: 'pushedTo',
          timestamp: commit.timestamp,
          title: 'Pushed',
          targetType: 'push',
          pushedCommit: commit.hash,
        },
      })
    ).toEqual(['git/wsl-nixos', 'gitlab/work'])
  })

  it('names only its own connection for a stash', () => {
    const stash = {
      source: 'git',
      connection: 'wsl-nixos',
      id: 'def456',
      timestamp: commit.timestamp,
      repo: 'api',
      author: 'me@example.com',
      type: 'stashed',
      message: 'On main: WIP',
      base: 'abc',
    } satisfies GitEntry
    expect(entryConnectionKeys(stash)).toEqual(['git/wsl-nixos'])
  })

  it('reads a commit an older server sent without its type as a commit', () => {
    // As sent before Git entries had a `type`.
    const typeless = {
      source: 'git',
      connection: commit.connection,
      id: commit.id,
      timestamp: commit.timestamp,
      repo: commit.repo,
      hash: commit.hash,
      message: commit.message,
      author: commit.author,
    }
    const message = decodeRuntimeMessage('activity', {
      epoch: 'e',
      authority: 'a',
      revision: 1,
      state: {
        kind: 'ready',
        log: {
          meta: { generated: commit.timestamp, start: commit.timestamp, end: commit.timestamp },
          summary: { connections: [], mergedCount: 1 },
          entries: [
            {
              ...typeless,
              githubEvent: {
                source: 'github',
                connection: 'oss',
                id: 'C_1',
                timestamp: commit.timestamp,
                repository: 'acme/api',
                type: 'committed',
                sha: commit.hash,
                branch: 'main',
              },
            },
          ],
        },
      },
    })
    const state = message?.event === 'activity' ? message.payload.state : null
    const entries = state?.kind === 'ready' ? state.log.entries : []
    expect(entries.map(entryConnectionKeys)).toEqual([['git/wsl-nixos', 'github/oss']])
  })
})
