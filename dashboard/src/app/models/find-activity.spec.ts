import { describe, expect, it } from 'vitest'
import type {
  ActivityEntry,
  CalendarEntry,
  GitEntry,
  GitLabEntry,
  JiraEntry,
} from '../generated/activity'
import type { ConnectionKey } from '../providers/connection'
import { createEntryAdapter } from '../providers/provider-adapter'
import { addDaysToKey } from '../utils/local-day'
import { findActivity, findDate, intentRows, type FindResult } from './find-activity'

const timestamp = '2026-11-17T10:10:00Z'
const sha = 'abcdef0123456789abcdef0123456789abcdef01'
const git = {
  source: 'git',
  connection: 'local',
  id: 'local-id',
  timestamp,
  type: 'committed',
  hash: sha,
  repo: 'localrepo',
  branch: 'localbranch',
  message: 'Local subject',
  author: 'Kev',
} satisfies GitEntry
const lab = {
  source: 'gitlab',
  connection: 'work',
  id: 'lab-id',
  timestamp,
  type: 'pushedTo',
  project: 'org/labrepo',
  branch: 'labbranch',
  title: 'Lab subject',
  pushedCommit: sha,
} satisfies GitLabEntry
const folded = {
  ...git,
  gitlabEvent: lab,
  githubEvent: {
    source: 'github',
    connection: 'oss',
    id: 'hub-id',
    timestamp,
    type: 'committed',
    sha,
    repository: 'org/hubrepo',
    branch: 'hubbranch',
    message: 'Undisplayed host message',
  },
} satisfies GitEntry

function find(query: string, entries: ActivityEntry[], active?: ConnectionKey[]): FindResult {
  const rows = entries.map(entry => createEntryAdapter(entry))
  return findActivity(rows, new Set(active ?? rows.flatMap(row => row.connections)), query)
}

function meeting(title: string, organizer?: string): CalendarEntry {
  return {
    source: 'calendar',
    connection: 'team',
    id: title,
    timestamp,
    title,
    organizer,
    durationMinutes: 45,
    meetingWeight: 'busy',
  }
}

describe('Find dates', () => {
  it.each([
    ['What kept me busy at 14 dec? ', '2026-12-14', 'What kept me busy'],
    ['What kept me busy 20 november?', '2026-11-20', 'What kept me busy'],
    ['Was habe ich am 14. Dez. gemacht?', '2026-12-14', 'Was habe ich gemacht'],
    ['Dec 14, 2025', '2025-12-14', ''],
    ['Review on 2026-12-14', '2026-12-14', 'Review'],
    ['PAY-42 on 14 December', '2026-12-14', 'PAY-42'],
    ['29 Feb 2024', '2024-02-29', ''],
    ['31 November', null, ''],
    ['2026-02-29', null, ''],
  ])('separates the calendar day in %s', (text, day, query) => {
    expect(findDate(text!, '2026-11-20', '2027-01-03')).toEqual({ day, query })
  })

  it('leaves identifiers and ordinary words alone', () => {
    for (const text of ['PAY-14 Dec', '14 decisions', 'owner/repo#20 November', 'December release'])
      expect(findDate(text, null, null)).toBeUndefined()
  })
})

describe('findActivity', () => {
  it('limits overviews to the requested local day and visible parts, keeping specific queries literal', () => {
    const rows = [createEntryAdapter(folded)]
    const active = new Set<ConnectionKey>(['gitlab/work'])
    const day = rows[0].dayKey
    const tomorrow = addDaysToKey(day, 1)
    for (const query of ['What did I work on yesterday?', 'Was habe ich gestern gemacht?']) {
      const result = intentRows('overview', rows, active, query, tomorrow)
      expect(result).toMatchObject([
        { source: 'gitlab', title: 'Lab subject', evidence: 'org/labrepo' },
      ])
      expect(intentRows('overview', rows, active, query, day)).toEqual([])
    }
    expect(intentRows('overview', rows, active, 'what did I do today', day)).toHaveLength(1)
    expect(intentRows('overview', rows, active, 'this week', tomorrow)).toHaveLength(1)
    expect(intentRows('overview', rows, active, 'last week', tomorrow)).toEqual([])
    expect(intentRows('overview', rows, active, 'letzte Woche', addDaysToKey(day, 7))).toHaveLength(
      1
    )
    expect(intentRows('person', rows, active, 'work with Kev')).toEqual([])
  })

  it('restricts person requests to whole visible names, and never invents greeting results', () => {
    const rows = [git, meeting('Review', 'Kevin Brown'), meeting('Design', 'Kev')].map(entry =>
      createEntryAdapter(entry)
    )
    const active = new Set(rows.flatMap(row => row.connections))
    expect(intentRows('person', rows, active, 'What did I discuss with Kevin?')).toMatchObject([
      { title: 'Review', evidence: 'Kevin Brown' },
    ])
    expect(intentRows('person', rows, active, 'work by Kev').map(row => row.title)).toEqual([
      'Local subject',
      'Design',
    ])
    expect(intentRows('greeting', rows, active, 'Hi')).toEqual([])
  })

  it('keeps keys whole, placing a typed key before a mention in a title', () => {
    const issue: JiraEntry = {
      source: 'jira',
      connection: 'team',
      id: 'ticket',
      timestamp,
      key: 'PAY-42',
      title: 'Repair',
      type: 'issueCreated',
      status: 'Open',
      issueType: 'Bug',
    }
    const result = find(' pay-42 ', [
      meeting('Review PAY-42'),
      { ...issue, key: 'PAY-420', id: 'other' },
      issue,
    ])
    expect(result.direct.map(row => row.trackKey)).toEqual([
      'jira/team/ticket',
      'calendar/team/Review PAY-42',
    ])
    expect(result.idOnly).toBe(true)
    expect([...result.relatedCandidates()]).toEqual([])
  })

  it('binds the reference to its own host and project, including a review line parent', () => {
    const rows: ActivityEntry[] = [
      { ...lab, type: 'opened', mrIid: 42 },
      { ...lab, id: 'issue', type: 'closed', issueIid: 42 },
      {
        source: 'github',
        connection: 'oss',
        id: 'comment',
        timestamp,
        repository: 'org/hubrepo',
        type: 'commentedOn',
        target: {
          kind: 'reviewLine',
          path: 'index.ts',
          pullRequest: { number: 42, title: 'Repair' },
        },
      },
    ]
    expect(find('org/labrepo!42', rows).direct.map(row => row.trackKey)).toEqual([
      'gitlab/work/lab-id',
    ])
    expect(find('org/hubrepo#42', rows).direct.map(row => row.title)).toEqual(['Repair'])
    const spaced = find('org/hubrepo #42', rows)
    expect(spaced.idOnly).toBe(true)
    expect(spaced.direct[0]?.evidence).toBe('org/hubrepo#42')
    expect(find('#42', rows).direct.map(row => row.trackKey)).toEqual([
      'gitlab/work/issue',
      'github/oss/comment',
    ])
    for (const id of ['!4', 'org/hubrepo!42', '#99', 'PAY-100', 'deadbee']) {
      const result = find(id, rows)
      expect(result.idOnly).toBe(true)
      expect(result.direct).toEqual([])
      expect([...result.relatedCandidates()]).toEqual([])
    }
  })

  it('matches a local hash from seven hex digits and checks distinct hashes beyond the five slots', () => {
    const copies = Array.from({ length: 5 }, (_, i) => ({ ...git, id: String(i) }))
    expect(find('localrepo abcdef0', [git]).direct[0]?.evidence).toContain(sha)
    expect(find('abcdef', copies).direct).toEqual([])
    expect(find(sha.toUpperCase(), copies).direct[0]?.evidence).toBe(sha)
    expect(find('abcdef0', copies).ambiguousPrefix).toBe(false)
    const result = find('ABCDEF0', [...copies, { ...git, hash: 'abcdef0f' + sha.slice(8) }])
    expect(result.ambiguousPrefix).toBe(true)
    expect(result.direct.map(row => row.trackKey)).toEqual(
      copies.map(entry => 'git/local/' + entry.id)
    )
  })

  it('ranks whole names, name prefixes, phrases, reordered words and cross-field matches', () => {
    const names = [
      meeting('Prefix', 'Kevin'),
      meeting('Another', 'Layla'),
      meeting('Whole', 'Kev Brown'),
    ]
    expect(find('kev', names).direct.map(row => row.evidence)).toEqual(['Kev Brown', 'Kevin'])
    expect(find('Laya', names).direct).toEqual([])
    const words = [meeting('FÜr', 'Login'), meeting('Login für'), meeting('Plan für login')]
    expect(find('fu\u0308r LOGIN', words).direct.map(row => row.title)).toEqual([
      'Plan für login',
      'Login für',
      'FÜr',
    ])
    expect(find('login missing', words).direct).toEqual([])
  })

  it('keeps plain evidence bounded and includes the matching end of a long field', () => {
    const organizer = 'Name '.repeat(30) + '\n\u202eLaya'
    const result = find('Laya', [meeting('Review', organizer)])
    const evidence = result.direct[0]?.evidence
    expect(evidence).toContain('Laya')
    expect(evidence).not.toMatch(/[\n\u202e]/)
    expect(evidence?.length).toBeLessThanOrEqual(96)
  })

  it('offers only real non-hit titles once, in input order, while there is room', () => {
    const first = meeting('First')
    const rows = [
      first,
      meeting('Match'),
      first,
      { ...meeting('Untitled'), title: undefined },
      meeting('Last'),
    ]
    const result = find('match', rows)
    expect([...result.relatedCandidates()].map(row => row.title)).toEqual(['First', 'Last'])
    expect([...find(' ', rows).relatedCandidates()]).toEqual([])
    const full = find('match', [
      ...Array.from({ length: 6 }, (_, i) => meeting('Match ' + i)),
      first,
    ])
    expect(full.direct).toHaveLength(5)
    expect([...full.relatedCandidates()]).toEqual([])
  })

  it('finds the visible stash base, standalone commit, release tag, event label and organizer', () => {
    const rows: ActivityEntry[] = [
      {
        source: 'git',
        connection: 'local',
        id: 'stash',
        timestamp,
        type: 'stashed',
        base: sha,
        repo: 'widgets',
        author: 'Kev',
      },
      folded.githubEvent,
      {
        source: 'github',
        connection: 'oss',
        id: 'release',
        timestamp,
        repository: 'org/widgets',
        type: 'released',
        release: { tag: 'v1.2.3', name: 'Spring', prerelease: false },
      },
      {
        source: 'system',
        connection: 'local',
        id: 'boot',
        timestamp,
        type: 'boot',
        label: 'Startup',
      },
      { ...meeting('Workshop', 'Laya'), source: 'outlook' },
    ]
    expect(find(sha, rows).direct.map(row => row.title)).toEqual([
      'Stashed changes',
      'Undisplayed host message',
    ])
    expect(find('v1.2.3', rows).direct[0]?.title).toBe('Spring')
    expect(find('startup', rows).direct[0]?.source).toBe('system')
    expect(find('laya', rows).direct[0]?.source).toBe('outlook')
  })

  it('uses only displayed fields and keeps internal IDs, links and bodies out of the results', () => {
    const rows: ActivityEntry[] = [
      { ...meeting('Invite'), description: 'privatebody', joinUrl: 'https://privateurl.test' },
      { ...lab, id: 'privateid', projectId: 98765, noteBody: 'privatecomment' },
      {
        source: 'figma',
        connection: 'team',
        timestamp,
        id: 'edit',
        type: 'versionSaved',
        fileName: 'Prototype',
        fileUrl: 'https://figma.com/privateurl',
        fileKey: 'privatekey',
        label: 'Launch',
        versionId: 'privateversion',
      },
    ]
    for (const query of [
      'privateid',
      'privatebody',
      'privateurl',
      'privatecomment',
      'privatekey',
      'privateversion',
      '98765',
    ]) {
      expect(find(query, rows).direct).toEqual([])
    }
    expect(find('launch', rows).direct[0]?.title).toBe('Prototype')
  })

  it.each([
    {
      connection: 'git/local',
      visible: 'localrepo',
      hidden: ['labrepo', 'lab', 'hubrepo', 'hubbranch'],
      title: 'Local subject',
    },
    {
      connection: 'gitlab/work',
      visible: 'labrepo',
      hidden: ['localrepo', 'local', 'kev', 'hubrepo', sha],
      title: 'Lab subject',
    },
    {
      connection: 'github/oss',
      visible: 'hubrepo',
      hidden: ['localrepo', 'local', 'kev', 'lab', 'labbranch'],
      title: 'Committed to hubbranch',
    },
  ] satisfies { connection: ConnectionKey; visible: string; hidden: string[]; title: string }[])(
    'isolates a folded row when only $connection is active',
    ({ connection, visible, hidden, title }) => {
      const search = (query: string): FindResult => find(query, [folded], [connection])
      for (const query of [...hidden, 'undisplayed']) expect(search(query).direct).toEqual([])
      const hit = search(visible)
      expect(hit.direct).toMatchObject([
        { trackKey: 'git/local/local-id', title, source: connection.split('/')[0] },
      ])
      expect([...hit.relatedCandidates()]).toEqual([])
      const candidates = [...search('other').relatedCandidates()]
      expect(candidates.map(row => row.title)).toEqual(connection === 'github/oss' ? [] : [title])
    }
  )

  it('does not use a hidden constituent for a fallback title, ambiguity or evidence', () => {
    const push = { ...folded, gitlabEvent: { ...lab, title: undefined } }
    const result = find('labbranch', [push], ['gitlab/work'])
    expect(result.direct).toMatchObject([{ title: 'Pushed to labbranch', source: 'gitlab' }])
    expect([...find('other', [push], ['gitlab/work']).relatedCandidates()]).toEqual([])
    const hidden = { ...git, connection: 'elsewhere', hash: 'abcdef0f' + sha.slice(8) }
    expect(find('abcdef0', [push, hidden], ['github/oss']).ambiguousPrefix).toBe(false)
    expect(find('local', [push], ['git/elsewhere']).direct).toEqual([])
    expect(find('subject', [folded]).direct).toHaveLength(1)
    expect(find('undisplayed', [folded]).direct).toEqual([])
  })
})
