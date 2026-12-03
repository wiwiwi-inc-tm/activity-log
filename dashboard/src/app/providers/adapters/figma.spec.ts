import { describe, expect, it } from 'vitest'
import { figmaEntries } from '../../testing/activity-fixtures'
import { createEntryAdapter } from '../provider-adapter'

describe('Figma adapter', () => {
  it('names a saved version and includes its description in details and search', () => {
    const adapter = createEntryAdapter(figmaEntries.versionSaved)

    expect(adapter.title).toBe('Checkout')
    expect(adapter.meta).toBe('Saved version “Checkout v2”')
    expect(adapter.badge).toEqual({ source: 'figma', label: 'Figma', icon: 'draw' })
    expect(adapter.detailFields).toEqual([
      { label: 'Activity', value: 'Saved version “Checkout v2”' },
      { label: 'Version', value: 'Checkout v2' },
      { label: 'Description', value: 'Updated form labels' },
      { label: 'Kind', value: 'Design' },
    ])
    expect(adapter.searchTerms).toEqual(
      expect.arrayContaining(['Checkout', 'Checkout v2', 'Updated form labels'])
    )
  })

  it('names an autosave and leaves the file name to the title', () => {
    const adapter = createEntryAdapter(figmaEntries.edited)

    expect(adapter.title).toBe('Checkout')
    expect(adapter.meta).toBe('Autosave')
    expect(adapter.detailFields).toEqual([{ label: 'Activity', value: 'Autosave' }])
  })

  it('keeps comment text out of the row and shows it, resolved, in the details', () => {
    const adapter = createEntryAdapter(figmaEntries.commented)

    expect(adapter.title).toBe('Checkout')
    expect(adapter.meta).toBe('Comment · Resolved')
    expect(adapter.meta).not.toContain('Looks good')
    expect(adapter.detailFields).toContainEqual({ label: 'Comment', value: 'Looks good' })
    expect(adapter.detailFields).toContainEqual({ label: 'Resolved', value: 'Yes' })
    expect(adapter.searchTerms).toContain('Looks good')
    expect(adapter.detailLink).toEqual({
      label: 'Open in Figma',
      url: figmaEntries.commented.fileUrl,
    })
  })

  it('shows a reply with an explicit fallback for missing comment text', () => {
    const adapter = createEntryAdapter(figmaEntries.replied)

    expect(adapter.title).toBe('Checkout')
    expect(adapter.meta).toBe('Reply')
    expect(adapter.detailFields).toEqual([
      { label: 'Activity', value: 'Reply' },
      { label: 'Comment', value: '(No comment text)' },
      { label: 'Kind', value: 'Design' },
    ])
    expect(adapter.searchTerms).not.toContain('(No comment text)')
  })

  it('names an editor other than Design in the row', () => {
    const adapter = createEntryAdapter({ ...figmaEntries.edited, editor: 'figjam' })

    expect(adapter.meta).toBe('FigJam · Autosave')
    expect(adapter.detailFields).toContainEqual({ label: 'Kind', value: 'FigJam' })
  })

  it('places the entry in its project and numbers comments and replies by their thread', () => {
    const comment = createEntryAdapter({ ...figmaEntries.commented, project: 'Shop', number: 14 })
    const reply = createEntryAdapter({ ...figmaEntries.replied, project: 'Shop', threadNumber: 14 })

    expect(comment.meta).toBe('Shop · Comment #14 · Resolved')
    expect(comment.detailFields).toContainEqual({ label: 'Project', value: 'Shop' })
    expect(comment.searchTerms).toContain('Shop')
    expect(reply.meta).toBe('Shop · Reply in #14')
    expect(reply.detailFields[0]).toEqual({ label: 'Activity', value: 'Reply in #14' })
  })
})
