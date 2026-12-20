import { FIND_LIMIT, type ActivityEntry, type FindIntent, type Source } from '../generated/activity'
import { changeReference } from '../providers/change-stack'
import { CODE_HOST_REFERENCE_PREFIX, githubAction, gitlabAction } from '../providers/code-host'
import type { ConnectionKey, EntryKey } from '../providers/connection'
import type { EntryUiAdapter } from '../providers/types'
import { NO_TITLE } from '../providers/utils'
import { addDaysToKey, isDayKey, mondayOf, todayKey, type DayKey } from '../utils/local-day'

export interface FindRow {
  readonly trackKey: EntryKey
  readonly source: Source
  readonly dayKey: DayKey
  readonly timeLabel: string
  readonly title: string
}

export interface DirectHit extends FindRow {
  readonly evidence?: string
}

export interface FindResult {
  readonly direct: readonly DirectHit[]
  readonly idOnly: boolean
  readonly ambiguousPrefix: boolean
  relatedCandidates(): Iterable<FindRow>
}

interface Fields {
  title?: string
  fallback?: string
  name?: string
  project?: string
  reference?: string
  hash?: string
  text?: string
}

// Only fields visible on this constituent. The folded adapter's meta and search terms
// mix connections, and its GitHub section shows the action but omits the commit message.
function fieldsOf(entry: ActivityEntry, folded: boolean): Fields {
  switch (entry.source) {
    case 'git':
      return {
        title: entry.message,
        fallback: entry.type === 'stashed' ? 'Stashed changes' : 'Commit',
        name: entry.author,
        project: entry.repo,
        ...(entry.type === 'stashed'
          ? { hash: entry.base }
          : { hash: entry.hash, text: entry.branch }),
      }
    case 'gitlab':
      return {
        title: entry.title,
        fallback: gitlabAction(entry).detail,
        project: entry.project,
        text: entry.branch,
        reference:
          entry.mrIid != null
            ? changeReference(CODE_HOST_REFERENCE_PREFIX.mergeRequest, entry.mrIid)
            : entry.issueIid != null
              ? changeReference(CODE_HOST_REFERENCE_PREFIX.issue, entry.issueIid)
              : undefined,
      }
    case 'github': {
      const project = entry.repository
      if (entry.type === 'committed') {
        return {
          title: folded ? undefined : entry.message,
          fallback: folded ? githubAction(entry).detail : 'Commit',
          project,
          hash: entry.sha,
          text: entry.branch,
        }
      }
      if (entry.type === 'released') {
        const { name, tag } = entry.release
        return { title: name ?? tag, project, text: tag }
      }
      const target =
        'pullRequest' in entry
          ? entry.pullRequest
          : entry.target.kind === 'reviewLine'
            ? entry.target.pullRequest
            : entry.target
      return {
        title: target.title,
        project,
        reference: changeReference(
          'kind' in target && target.kind === 'issue'
            ? CODE_HOST_REFERENCE_PREFIX.issue
            : CODE_HOST_REFERENCE_PREFIX.pullRequest,
          target.number
        ),
      }
    }
    case 'jira':
      return { title: entry.title, reference: entry.key }
    case 'calendar':
    case 'outlook':
      return { title: entry.title, name: entry.organizer, text: entry.location }
    case 'figma':
      return {
        title: entry.fileName,
        project: entry.project,
        text: entry.type === 'versionSaved' ? entry.label : undefined,
      }
    case 'system':
      return { title: entry.label ?? entry.type }
  }
}

function* visibleParts(
  entry: ActivityEntry,
  active: ReadonlySet<ConnectionKey>
): Iterable<ActivityEntry> {
  if (active.has(`${entry.source}/${entry.connection}`)) yield entry
  // Older servers omit type on commits.
  if (entry.source !== 'git' || entry.type === 'stashed') return
  const { gitlabEvent, githubEvent } = entry
  if (gitlabEvent && active.has(`gitlab/${gitlabEvent.connection}`)) yield gitlabEvent
  if (githubEvent && active.has(`github/${githubEvent.connection}`)) yield githubEvent
}

function normalize(text: string): string {
  return text.normalize().trim().toLowerCase()
}

// Keep the punctuation in PAY-42, #42 and !42. Word comparison must never turn a
// complete identifier into a substring match.
function words(text: string): string[] {
  return (
    normalize(text).match(
      /[a-z][a-z0-9_]*-\d+(?![\p{L}\p{M}\p{N}_])|[#!]\d+|[\p{L}\p{M}\p{N}]+/gu
    ) ?? []
  )
}

const HASH = /^[a-f0-9]{7,64}$/

interface Query {
  terms: string[]
  phrase: string
  reference: string
  scope?: string
  idOnly: boolean
}

function queryOf(text: string): Query {
  const value = normalize(text)
  // A space before a reference is a scope separator only for a project path.
  // "fix #42" can still match a title word and an issue number.
  const change =
    /^([^#!\s]+)?([#!]\d+)$/.exec(value) ?? /^([^#!\s]+\/[^#!\s]+)\s+([#!]\d+)$/.exec(value)
  const idOnly = HASH.test(value) || !!change || /^[a-z][a-z0-9_]*-\d+$/.test(value)
  const terms = words(value)
  return {
    idOnly,
    terms,
    phrase: ` ${terms.join(' ')} `,
    scope: change?.[1],
    reference: change?.[2] ?? value,
  }
}

enum Rank {
  Reference,
  Hash,
  Prefix,
  Name,
  NamePrefix,
  TitlePhrase,
  TitleWords,
  AcrossFields,
}

interface Match {
  rank: Rank
  evidence?: string
}

function match(fields: Fields, query: Query): Match | undefined {
  const { reference, project, hash, name, title, text } = fields
  if (
    reference &&
    normalize(reference) === query.reference &&
    (!query.scope || (project && normalize(project) === query.scope))
  ) {
    return { rank: Rank.Reference, evidence: project ? project + reference : reference }
  }
  if (query.scope) return
  const { terms, phrase } = query
  const sha = hash && normalize(hash)
  if (sha && HASH.test(query.reference) && sha.startsWith(query.reference)) {
    return { rank: sha === query.reference ? Rank.Hash : Rank.Prefix, evidence: hash }
  }
  if (name && !query.idOnly) {
    const parts = words(name)
    if (` ${parts.join(' ')} `.includes(phrase)) return { rank: Rank.Name, evidence: name }
    if (terms.length === 1 && parts.some(part => part.startsWith(terms[0]))) {
      return { rank: Rank.NamePrefix, evidence: name }
    }
  }
  const subject = words(title ?? '')
  if (` ${subject.join(' ')} `.includes(phrase)) return { rank: Rank.TitlePhrase }
  const remaining = new Set(terms)
  for (const word of subject) remaining.delete(word)
  if (!remaining.size) return { rank: Rank.TitleWords }
  const evidence: string[] = []
  for (const field of [name, project, reference, text]) {
    if (!field) continue
    const before = remaining.size
    for (const word of words(field)) remaining.delete(word)
    if (before !== remaining.size) evidence.push(field)
    if (!remaining.size) return { rank: Rank.AcrossFields, evidence: evidence.join(' · ') }
  }
  if (sha && [...remaining].every(term => HASH.test(term) && sha.startsWith(term))) {
    return { rank: Rank.AcrossFields, evidence: [...evidence, hash].join(' · ') }
  }
  return undefined
}

function excerpt(value: string, terms: string[]): string {
  const plain = value
    .normalize()
    .replace(/[\p{Cc}\p{Bidi_Control}\s]+/gu, ' ')
    .trim()
  if (plain.length <= 96) return plain
  const lower = plain.toLowerCase()
  const at = terms.reduce((last, term) => Math.max(last, lower.indexOf(term)), 0)
  const start = Math.min(plain.length - 94, Math.max(0, at - 24))
  return (
    (start ? '…' : '') + plain.slice(start, start + 94) + (start + 94 < plain.length ? '…' : '')
  )
}

// Match calendar names, never arbitrary three-letter prefixes of project names.
const months = new Map<string, string>()
for (const locale of ['en', 'de']) {
  for (const month of ['short', 'long'] as const) {
    const format = new Intl.DateTimeFormat(locale, { month })
    for (let i = 0; i < 12; i++) {
      const name = format
        .format(new Date(2026, i, 1))
        .toLowerCase()
        .replace(/\.$/, '')
      months.set(name, String(i + 1).padStart(2, '0'))
    }
  }
}
months.set('sept', '09')
const monthNames = [...months.keys()].join('|')
const calendarDate = new RegExp(
  String.raw`(?<![\p{L}\p{N}_#!-])(?:(?:at|on|am)\s+)?(?:(\d{4}-\d{2}-\d{2})|(?:(\d{1,2})\.?\s+(${monthNames})\.?|(${monthNames})\.?\s+(\d{1,2}))(?:,?\s+(\d{4}))?)(?![\p{L}\p{N}_-])`,
  'iu'
)

/** Remove a calendar constraint before classification. A null day is an impossible date. */
export function findDate(
  text: string,
  from: DayKey | null,
  to: DayKey | null
): { day: DayKey | null; query: string } | undefined {
  const match = calendarDate.exec(text)
  if (!match) return
  const [whole, iso, dayFirst, monthLast, monthFirst, dayLast, year] = match
  let key = iso
  if (!key) {
    const month = months.get((monthLast ?? monthFirst).toLowerCase())
    const suffix = '-' + month + '-' + (dayFirst ?? dayLast).padStart(2, '0')
    const endYear = Number((to ?? from ?? todayKey()).slice(0, 4))
    key = (year ?? endYear) + suffix
    // A range spanning New Year may put December in the preceding year.
    if (!year && from && to && key > to && endYear - 1 + suffix >= from) key = endYear - 1 + suffix
  }
  const query = text
    .replace(whole, ' ')
    .replace(/\s+/gu, ' ')
    .trim()
    .replace(/[?!.,]+$/, '')
    .trim()
  return { day: isDayKey(key) ? key : null, query }
}

// Resolve calendar words on the user's clock. Only narrow the already selected dates.
function period(terms: string[], today: DayKey): readonly [DayKey, DayKey] | undefined {
  if (terms.includes('yesterday') || terms.includes('gestern')) {
    const yesterday = addDaysToKey(today, -1)
    return [yesterday, yesterday]
  }
  if (terms.includes('today') || terms.includes('heute')) return [today, today]
  if (terms.includes('week') || terms.includes('woche')) {
    const last = terms.includes('last') || terms.includes('letzte') || terms.includes('letzten')
    const start = addDaysToKey(mondayOf(today), last ? -7 : 0)
    return [start, addDaysToKey(start, 6)]
  }
  return undefined
}

/** The classifier chooses the intent. Only the visible entry can supply a name or title. */
export function intentRows(
  intent: FindIntent,
  entries: readonly EntryUiAdapter[],
  active: ReadonlySet<ConnectionKey>,
  query: string,
  today = todayKey()
): DirectHit[] {
  if (intent === 'greeting') return []
  const terms = words(query)
  const range = period(terms, today)
  const rows: DirectHit[] = []
  for (const { entry, trackKey, dayKey, timeLabel } of entries) {
    if (range && (dayKey < range[0] || dayKey > range[1])) continue
    for (const part of visibleParts(entry, active)) {
      if (part.source === 'system') continue
      const fields = fieldsOf(part, part !== entry)
      if (
        intent === 'person' &&
        !words(fields.name ?? '').some(name => name.length > 1 && terms.includes(name))
      )
        continue
      rows.push({
        trackKey,
        source: part.source,
        dayKey,
        timeLabel,
        title: fields.title?.trim() || fields.fallback || NO_TITLE,
        evidence: intent === 'person' ? fields.name : (fields.project ?? fields.reference),
      })
      break
    }
    if (rows.length === FIND_LIMIT) break
  }
  return rows
}

/** Entries are already in Timeline order and in range, before its substring filter. */
export function findActivity(
  entries: readonly EntryUiAdapter[],
  active: ReadonlySet<ConnectionKey>,
  query: string,
  suggest = true
): FindResult {
  const parsed = queryOf(query)
  type Ranked = { rank: Rank; hit: DirectHit }
  const hits: Ranked[] = []
  const hashes = new Set<string>()
  const seen = new Set<EntryKey>()
  const candidates: FindRow[] = []

  for (const { entry, trackKey, dayKey, timeLabel } of entries) {
    if (!parsed.terms.length) break
    if (seen.has(trackKey)) continue
    seen.add(trackKey)
    let best: Ranked | undefined
    let candidate: FindRow | undefined
    for (const part of visibleParts(entry, active)) {
      const fields = fieldsOf(part, part !== entry)
      const row = { trackKey, source: part.source, dayKey, timeLabel }
      const title = fields.title?.trim()
      if (suggest && title && !candidate && !parsed.idOnly && hits.length < FIND_LIMIT)
        candidate = { ...row, title }
      const found = match(fields, parsed)
      if (!found) continue
      if (found.rank === Rank.Prefix && fields.hash) hashes.add(normalize(fields.hash))
      if (best && best.rank <= found.rank) continue
      const hit = { ...row, title: title || fields.fallback || NO_TITLE }
      best = {
        rank: found.rank,
        hit: found.evidence ? { ...hit, evidence: excerpt(found.evidence, parsed.terms) } : hit,
      }
    }
    if (best) hits.push(best)
    else if (candidate) candidates.push(candidate)
  }

  const direct = hits
    .sort((a, b) => a.rank - b.rank)
    .slice(0, FIND_LIMIT)
    .map(({ hit }) => hit)
  return {
    direct,
    idOnly: parsed.idOnly,
    ambiguousPrefix: hashes.size > 1,
    relatedCandidates: () => (direct.length < FIND_LIMIT ? candidates : []),
  }
}
