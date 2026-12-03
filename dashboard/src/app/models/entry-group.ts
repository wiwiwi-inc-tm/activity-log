import type { EntryUiAdapter } from '../providers/types'

/** What a group the details list is: one run of entries, or entries that overlap in time. */
export type EntryGroupKind =
  { readonly kind: 'run'; readonly plural: string } | { readonly kind: 'overlap' }

/** A run where every entry shares one run key, as a Timeline row of a run lists them. */
export function entryGroupKind(entries: readonly EntryUiAdapter[]): EntryGroupKind {
  const run = entries[0]?.run
  return run && entries.every(entry => entry.run?.key === run.key)
    ? { kind: 'run', plural: run.plural }
    : { kind: 'overlap' }
}

/** `3 overlapping events`, `4 autosaves` */
export function groupHeadingOf(group: EntryGroupKind, count: number): string {
  return group.kind === 'run' ? `${count} ${group.plural}` : `${count} overlapping events`
}

/** The group's name for its stepper: `Overlapping events`, `Autosaves`. */
export function groupNameOf(group: EntryGroupKind): string {
  if (group.kind === 'overlap') return 'Overlapping events'
  return group.plural.charAt(0).toUpperCase() + group.plural.slice(1)
}
