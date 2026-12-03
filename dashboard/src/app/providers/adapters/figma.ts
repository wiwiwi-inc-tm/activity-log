import type { FigmaActivity, FigmaEditor, FigmaEntry } from '../../generated/activity'
import {
  EntryUiAdapter,
  ProviderUiAdapterDefinition,
  type EntryRun,
  type ProviderDetailField,
} from '../types'
import { createBadge, toDefinedStrings } from '../utils'

const editorLabels: Readonly<Record<FigmaEditor, string>> = {
  figma: 'Design',
  figjam: 'FigJam',
  slides: 'Slides',
  buzz: 'Buzz',
  sites: 'Sites',
  make: 'Make',
}

const NO_COMMENT = '(No comment text)'

interface ActivityView {
  /** What happened, as the row and the details' Activity field say it. */
  readonly action: string
  /** A state the row adds after the action, such as a resolved comment's. */
  readonly state: string | null
  readonly searchTerms: readonly string[]
  readonly detailFields: readonly ProviderDetailField[]
}

function activityView(activity: FigmaActivity): ActivityView {
  switch (activity.type) {
    case 'versionSaved': {
      const detailFields = [{ label: 'Version', value: activity.label }]
      if (activity.description) {
        detailFields.push({ label: 'Description', value: activity.description })
      }
      return {
        action: `Saved version “${activity.label}”`,
        state: null,
        searchTerms: toDefinedStrings([activity.label, activity.description]),
        detailFields,
      }
    }
    case 'edited':
      return { action: 'Autosave', state: null, searchTerms: [], detailFields: [] }
    case 'commented':
      return {
        action: activity.number === undefined ? 'Comment' : `Comment #${activity.number}`,
        state: activity.resolved ? 'Resolved' : null,
        searchTerms: toDefinedStrings([activity.message]),
        detailFields: [
          { label: 'Comment', value: activity.message ?? NO_COMMENT },
          { label: 'Resolved', value: activity.resolved ? 'Yes' : 'No' },
        ],
      }
    case 'replied':
      return {
        action:
          activity.threadNumber === undefined ? 'Reply' : `Reply in #${activity.threadNumber}`,
        state: null,
        searchTerms: toDefinedStrings([activity.message]),
        detailFields: [{ label: 'Comment', value: activity.message ?? NO_COMMENT }],
      }
  }
  const exhaustive: never = activity
  return exhaustive
}

/**
 * Autosaves of one file whose runs start at the same place, which the backend tells, lie between
 * the same two named versions, so a hidden named version still ends a run. One whose start the
 * backend could not tell joins none.
 */
function autosaveRun(entry: FigmaEntry): EntryRun | null {
  if (entry.type !== 'edited' || !entry.runStart) return null
  return {
    key: JSON.stringify([entry.connection, entry.fileKey, entry.runStart]),
    plural: 'autosaves',
  }
}

class FigmaEntryUiAdapter extends EntryUiAdapter<FigmaEntry> {
  constructor(provider: FigmaProviderAdapter, entry: FigmaEntry) {
    const entryIcon = provider.providerIcon
    const badge = createBadge(provider.source, provider.label, entryIcon)
    const activity = activityView(entry)
    // The title is the file's name, so the details do not repeat it as a field.
    const fileFields: ProviderDetailField[] = []
    if (entry.project) {
      fileFields.push({ label: 'Project', value: entry.project })
    }
    if (entry.editor) {
      fileFields.push({ label: 'Kind', value: editorLabels[entry.editor] })
    }
    // Design is Figma's own editor; the others are named where they differ.
    const editor = entry.editor && entry.editor !== 'figma' ? editorLabels[entry.editor] : null

    super(provider, entry, {
      title: entry.fileName,
      meta: toDefinedStrings([entry.project, editor, activity.action, activity.state]).join(' · '),
      entryIcon,
      searchTerms: toDefinedStrings([
        entry.fileName,
        entry.project,
        activity.action,
        ...activity.searchTerms,
      ]),
      calendarDurationMinutes: null,
      detailFields: [
        { label: 'Activity', value: activity.action },
        ...activity.detailFields,
        ...fileFields,
      ],
      detailLink: { label: 'Open in Figma', url: entry.fileUrl },
      run: autosaveRun(entry),
      badge,
      badges: [badge],
      detailSections: [],
      styleKey: provider.source,
    })
  }
}

class FigmaProviderAdapter extends ProviderUiAdapterDefinition<
  'figma',
  FigmaEntry,
  FigmaEntryUiAdapter
> {
  readonly source = 'figma' as const
  readonly label = 'Figma'
  readonly providerIcon = 'draw'

  create(entry: FigmaEntry): FigmaEntryUiAdapter {
    return new FigmaEntryUiAdapter(this, entry)
  }
}

export const figmaAdapter = new FigmaProviderAdapter()
