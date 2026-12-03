import { describe, expect, it } from 'vitest'
import { createEntryAdapter } from '../providers/provider-adapter'
import type { EntryUiAdapter } from '../providers/types'
import { activityLog, figmaEntries } from '../testing/activity-fixtures'
import { entryGroupKind } from './entry-group'

const autosave = (id: string, after?: string): EntryUiAdapter =>
  createEntryAdapter({
    ...figmaEntries.edited,
    id,
    versionId: id,
    runStart: after === undefined ? undefined : { kind: 'afterVersion', versionId: after },
  })

describe('entryGroupKind', () => {
  it('names a group of one run by its entries', () => {
    expect(entryGroupKind([autosave('1', '9'), autosave('2', '9')])).toEqual({
      kind: 'run',
      plural: 'autosaves',
    })
  })

  it('reads entries of different runs or of no run as overlapping', () => {
    const [git] = activityLog.entries.map(createEntryAdapter)
    expect(entryGroupKind([autosave('1', '9'), autosave('2', '10')])).toEqual({ kind: 'overlap' })
    expect(entryGroupKind([autosave('1'), git!])).toEqual({ kind: 'overlap' })
    expect(entryGroupKind([])).toEqual({ kind: 'overlap' })
  })
})
