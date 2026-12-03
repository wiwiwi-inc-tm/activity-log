import type { GitEntry } from '../../generated/activity'
import {
  EntryUiAdapter,
  ProviderUiAdapterDefinition,
  type EntryDetailSection,
  type EntryUiAdapterInit,
  type ProviderDetailField,
} from '../types'
import { createBadge, joinParts, toDefinedStrings } from '../utils'
import { githubAdapter } from './github'
import { gitlabAdapter } from './gitlab'

type GitCommitEntry = Extract<GitEntry, { type: 'committed' }>
type GitStashEntry = Extract<GitEntry, { type: 'stashed' }>

class GitEntryUiAdapter extends EntryUiAdapter<GitEntry> {
  constructor(provider: GitProviderAdapter, entry: GitEntry) {
    // An older server sends commits without `type`: anything but a stash is a commit.
    super(
      provider,
      entry,
      entry.type === 'stashed' ? stashInit(provider, entry) : commitInit(provider, entry)
    )
  }
}

function commitInit(provider: GitProviderAdapter, entry: GitCommitEntry): EntryUiAdapterInit {
  const detailFields: ProviderDetailField[] = [
    { label: 'Repository', value: entry.repo },
    { label: 'Branch', value: entry.branch ?? '' },
    { label: 'Commit', value: entry.hash },
    { label: 'Author', value: entry.author },
    { label: 'Message', value: entry.message },
    { label: 'GitLab event', value: entry.gitlabEvent?.title ?? '' },
  ].filter(field => field.value)
  const gitlab = entry.gitlabEvent ? gitlabAdapter.create(entry.gitlabEvent) : null
  const github = entry.githubEvent ? githubAdapter.create(entry.githubEvent) : null
  const hosts = [
    gitlab && { entry: gitlab, label: 'Lab' },
    github && { entry: github, label: 'Hub' },
  ].filter(host => host !== null)
  const detailSections: EntryDetailSection[] = hosts.length
    ? [
        {
          source: provider.source,
          title: provider.label,
          icon: provider.providerIcon,
          fields: detailFields,
        },
        ...hosts.map(({ entry }) => ({
          source: entry.source,
          title: entry.provider.label,
          icon: entry.provider.providerIcon,
          fields: entry.detailFields,
        })),
      ]
    : []
  const badge = createBadge(provider.source, provider.label, 'commit')
  if (hosts.length) {
    badge.splits = hosts.map(({ entry, label }) => ({ source: entry.source, label }))
  }
  const badges = hosts.length
    ? [
        createBadge(provider.source, provider.label, provider.providerIcon),
        ...hosts.map(({ entry }) => entry.badge),
      ]
    : [badge]

  return {
    title: entry.message ?? '',
    meta: joinParts([entry.repo, entry.branch, entry.hash?.slice(0, 7), entry.gitlabEvent?.title]),
    entryIcon: 'commit',
    searchTerms: toDefinedStrings([
      entry.message,
      entry.branch,
      entry.repo,
      ...hosts.flatMap(({ entry }) => entry.searchTerms),
    ]),
    calendarDurationMinutes: null,
    detailFields,
    detailLink: github?.detailLink,
    badge,
    badges,
    detailSections,
    styleKey: [provider.source, ...hosts.map(({ entry }) => entry.source)].join(' '),
  }
}

function stashInit(provider: GitProviderAdapter, entry: GitStashEntry): EntryUiAdapterInit {
  const detailFields: ProviderDetailField[] = [
    { label: 'Repository', value: entry.repo },
    { label: 'Stash', value: entry.message ?? '' },
    { label: 'Made on commit', value: entry.base },
    { label: 'Author', value: entry.author },
  ].filter(field => field.value)
  const badge = createBadge(provider.source, provider.label, STASH_ICON)

  return {
    title: entry.message ?? 'Stashed changes',
    meta: joinParts([entry.repo, 'stash', entry.base.slice(0, 7)]),
    entryIcon: STASH_ICON,
    searchTerms: toDefinedStrings([entry.message, entry.repo, 'stash']),
    calendarDurationMinutes: null,
    detailFields,
    badge,
    badges: [badge],
    detailSections: [],
    styleKey: provider.source,
  }
}

const STASH_ICON = 'inventory_2'

class GitProviderAdapter extends ProviderUiAdapterDefinition<'git', GitEntry, GitEntryUiAdapter> {
  readonly source = 'git' as const
  readonly label = 'Git'
  readonly providerIcon = 'commit'

  create(entry: GitEntry): GitEntryUiAdapter {
    return new GitEntryUiAdapter(this, entry)
  }
}

export const gitAdapter = new GitProviderAdapter()
