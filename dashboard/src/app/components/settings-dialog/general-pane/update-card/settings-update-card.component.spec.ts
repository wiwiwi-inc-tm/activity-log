import { TestBed } from '@angular/core/testing'
import { render, screen } from '@testing-library/angular'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'
import type { UpdateState } from '../../../../generated/activity'
import {
  MockBackendTransport,
  provideMockBackend,
  updateInfoOf,
  updateOffer,
} from '../../../../testing/activity-fixtures'
import { BackendFailure } from '../../../../services/backend/backend-failure'
import { NoticeService } from '../../../../services/notice.service'
import { UPDATE_FAILURE_TEXT, UPDATES_OFF_TEXT } from '../../../update/update-text'
import { SettingsUpdateCardComponent } from './settings-update-card.component'

const AT = '2026-12-11T09:00:00Z'

async function renderCard(state: UpdateState): Promise<MockBackendTransport> {
  const backend = new MockBackendTransport()
  backend.updateInfo = updateInfoOf(state)
  await render(SettingsUpdateCardComponent, { providers: [provideMockBackend(backend)] })
  return backend
}

describe('SettingsUpdateCardComponent', () => {
  it('says why a check failed offline, and offers to check again', async () => {
    const backend = await renderCard({
      state: 'checkFailed',
      failure: 'offline',
      offer: null,
      at: AT,
    })

    expect(screen.getByText('Activity Log 1.3.0')).toBeTruthy()
    expect(screen.getByText(new RegExp(escape(UPDATE_FAILURE_TEXT.offline)))).toBeTruthy()
    expect(screen.queryByRole('button', { name: /Update and restart/ })).toBeNull()

    backend.updateInfo = updateInfoOf({ state: 'upToDate', checkedAt: AT }, 2)
    await userEvent.click(screen.getByRole('button', { name: 'Check for updates' }))
    expect(await screen.findByText("You're on the latest version.")).toBeTruthy()
  })

  it('says here why the desktop app refused a check, and raises no notice', async () => {
    const backend = await renderCard({ state: 'upToDate', checkedAt: AT })
    backend.updateError = new BackendFailure('internal', 'The updater is not running')

    await userEvent.click(screen.getByRole('button', { name: 'Check for updates' }))

    expect((await screen.findByRole('alert')).textContent).toContain('Checking for updates failed')
    expect(TestBed.inject(NoticeService).current()).toBeNull()
  })

  it('offers the update through the native dialog, naming its version', async () => {
    const backend = await renderCard({ state: 'available', offer: updateOffer, checkedAt: AT })

    expect(screen.getByText('Activity Log 1.4.0 is available.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Update and restart…' }))

    expect(backend.requests).toContainEqual({ version: '1.4.0' })
  })

  it('opens the release page where this copy cannot update itself', async () => {
    const offer = { ...updateOffer, delivery: 'releasePage' as const }
    const backend = await renderCard({ state: 'available', offer, checkedAt: AT })

    await userEvent.click(screen.getByRole('button', { name: 'Open release page' }))

    expect(backend.openedUrls).toEqual([offer.releasePage])
  })

  it('shows the download as a progress bar and checks nothing meanwhile', async () => {
    await renderCard({
      state: 'downloading',
      offer: updateOffer,
      receivedBytes: 300,
      totalBytes: 1200,
    })

    expect(
      screen.getByRole('progressbar', { name: 'Update progress' }).getAttribute('aria-valuenow')
    ).toBe('25')
    expect(screen.getByRole('button', { name: 'Check for updates' }).hasAttribute('disabled')).toBe(
      true
    )
  })

  it('says why updates are off, with nothing to check', async () => {
    await renderCard({ state: 'off', reason: 'notBundled' })

    expect(screen.getByText(UPDATES_OFF_TEXT.notBundled)).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Check for updates' }).hasAttribute('disabled')).toBe(
      true
    )
  })

  it('shows nothing where the backend says nothing about updates, as in the browser', async () => {
    const { container } = await render(SettingsUpdateCardComponent, {
      providers: [provideMockBackend(new MockBackendTransport())],
    })

    expect(container.textContent?.trim()).toBe('')
  })
})

/** `text` as a pattern that matches it literally. */
function escape(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}
