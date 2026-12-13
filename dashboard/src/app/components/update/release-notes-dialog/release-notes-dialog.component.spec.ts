import { TestBed } from '@angular/core/testing'
import { MatDialog } from '@angular/material/dialog'
import { screen, within } from '@testing-library/angular'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'
import type { UpdateOffer } from '../../../generated/activity'
import {
  MockBackendTransport,
  provideMockBackend,
  updateOffer,
} from '../../../testing/activity-fixtures'
import { openReleaseNotes } from './release-notes-dialog.component'

/** Opens the notes of `offer`; resolves whether the user chose Download. */
function show(offer: UpdateOffer, backend = new MockBackendTransport()): Promise<boolean> {
  TestBed.configureTestingModule({ providers: [provideMockBackend(backend)] })
  return openReleaseNotes(TestBed.inject(MatDialog), offer)
}

describe('openReleaseNotes', () => {
  it('shows the notes as text: nothing in them becomes an image or a link', async () => {
    const notes =
      '### Fixed\n<img src="https://example.com/x.png">\n[Read more](https://example.com)'
    void show({ ...updateOffer, notes })

    const dialog = await screen.findByRole('dialog', { name: 'Activity Log 1.4.0' })
    expect(dialog.querySelector('.notes-text')?.textContent).toBe(notes)
    expect(dialog.querySelector('img')).toBeNull()
    expect(within(dialog).queryByRole('link')).toBeNull()
  })

  it('links to what is new on the release page only where the release has no notes', async () => {
    const backend = new MockBackendTransport()
    void show(updateOffer, backend)

    const link = await screen.findByRole('link', { name: "What's new" })
    await userEvent.click(link)

    // Through `appExternalLink`: the app opens it outside, in the default browser.
    expect(backend.openedUrls).toEqual([updateOffer.releasePage])
  })

  it('resolves false on Not now', async () => {
    const answer = show(updateOffer)

    await userEvent.click(await screen.findByRole('button', { name: 'Not now' }))

    expect(await answer).toBe(false)
  })

  it('resolves true on Download', async () => {
    const answer = show({ ...updateOffer, notes: 'Fixed the week view.' })

    await userEvent.click(await screen.findByRole('button', { name: 'Download' }))

    expect(await answer).toBe(true)
  })

  it('resolves false when dismissed without an answer', async () => {
    const answer = show(updateOffer)
    await screen.findByRole('dialog')

    TestBed.inject(MatDialog).closeAll()

    expect(await answer).toBe(false)
  })
})
