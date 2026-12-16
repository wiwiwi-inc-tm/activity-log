import { TestBed } from '@angular/core/testing'
import { render, screen } from '@testing-library/angular'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import {
  MockBackendTransport,
  provideMockBackend,
  updateInfoOf,
  updateOffer,
} from '../../../testing/activity-fixtures'
import { BackendFailure } from '../../../services/backend/backend-failure'
import type { UpdateState } from '../../../generated/activity'
import { NoticeService } from '../../../services/notice.service'
import { UPDATE_FAILURE_TEXT, UPDATES_OFF_TEXT } from '../update-text'
import { UpdateButtonComponent } from './update-button.component'

const AT = '2026-12-13T09:00:00Z'

async function renderFooter(state: UpdateState): Promise<MockBackendTransport> {
  const backend = new MockBackendTransport()
  backend.updateInfo = updateInfoOf(state)
  await render(UpdateButtonComponent, {
    inputs: { settings: true },
    providers: [provideMockBackend(backend)],
  })
  await screen.findByText('Activity Log 1.3.0')
  return backend
}

describe('UpdateButtonComponent', () => {
  it('announces an uncertain installation without an idle, progress or retry action', async () => {
    const backend = await renderFooter({
      state: 'failed',
      failure: 'installUncertain',
      offer: null,
    })
    const status = await screen.findByText(
      'The installer may still be running. Verify its status and the installed version. Further updates are blocked in this session.'
    )
    expect(status.getAttribute('aria-live')).toBe('polite')
    expect(screen.getByRole('button').getAttribute('aria-disabled')).toBe('true')
    expect(screen.queryByRole('progressbar')).toBeNull()
    expect(backend.updateCalls).toEqual([])
  })

  it('points an ordinary failed installation to Logs and keeps explicit retry', async () => {
    await renderFooter({ state: 'failed', failure: 'failed', offer: updateOffer })
    expect(
      await screen.findByText(/Open Settings › Logs/, { selector: '[aria-live]' })
    ).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Check for updates' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Try again…' })).toBeTruthy()
  })

  it('says why a check failed offline, and offers to check again', async () => {
    const backend = await renderFooter({ state: 'failed', failure: 'offline', offer: null })

    expect(screen.getByText('Activity Log 1.3.0')).toBeTruthy()
    expect(
      screen.getByText(new RegExp(escape(UPDATE_FAILURE_TEXT.offline)), { selector: '[aria-live]' })
    ).toBeTruthy()
    expect(screen.queryByRole('button', { name: /Try again|Download/ })).toBeNull()

    await userEvent.click(screen.getByRole('button', { name: 'Check for updates' }))
    expect(backend.updateCalls).toEqual([{ command: 'check' }])
    expect(await screen.findByText('Checking for updates…')).toBeTruthy()
  })

  it('says here why the desktop app refused a check, and raises no notice', async () => {
    const backend = await renderFooter({ state: 'idle', checkedAt: AT })
    expect(screen.getByText("You're on the latest version.")).toBeTruthy()
    backend.updateError = new BackendFailure('internal', 'The updater is not running')

    await userEvent.click(screen.getByRole('button', { name: 'Check for updates' }))

    expect((await screen.findByRole('alert')).textContent).toContain('Checking for updates failed')
    expect(screen.queryByText("You're on the latest version.")).toBeNull()
    expect(TestBed.inject(NoticeService).current()).toBeNull()
  })

  it('shows the notes before it downloads the update on offer', async () => {
    const backend = await renderFooter({ state: 'available', offer: updateOffer })

    expect(screen.getByText('Activity Log 1.4.0 is available.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Download…' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Download' }))

    await vi.waitFor(() =>
      expect(backend.updateCalls).toEqual([{ command: 'download', version: '1.4.0' }])
    )
    expect(await screen.findByRole('progressbar', { name: 'Update progress' })).toBeTruthy()
  })

  it('tries a failed update again through its notes', async () => {
    await renderFooter({ state: 'failed', failure: 'badSignature', offer: updateOffer })

    expect(
      screen.getByText(new RegExp(escape(UPDATE_FAILURE_TEXT.badSignature)), {
        selector: '[aria-live]',
      })
    ).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Try again…' }))

    expect(await screen.findByRole('dialog', { name: 'Activity Log 1.4.0' })).toBeTruthy()
  })

  it('installs the downloaded update once confirmed, and checks nothing meanwhile', async () => {
    const backend = await renderFooter({ state: 'ready', offer: updateOffer })
    expect(screen.queryByRole('button', { name: 'Check for updates' })).toBeNull()

    await userEvent.click(screen.getByRole('button', { name: 'Install and restart…' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Update and restart' }))

    await vi.waitFor(() =>
      expect(backend.updateCalls).toEqual([{ command: 'install', version: '1.4.0' }])
    )
  })

  it('shows the download as a progress bar and checks nothing meanwhile', async () => {
    await renderFooter({
      state: 'downloading',
      offer: updateOffer,
      receivedBytes: 300,
      totalBytes: 1200,
    })

    expect(
      screen.getByRole('progressbar', { name: 'Update progress' }).getAttribute('aria-valuenow')
    ).toBe('25')
    expect(screen.queryByRole('button', { name: 'Check for updates' })).toBeNull()
  })

  it('says why updates are off, with nothing to check', async () => {
    await renderFooter({ state: 'off', reason: 'notBundled' })

    expect(screen.getByText(UPDATES_OFF_TEXT.notBundled)).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Check for updates' })).toBeNull()
  })

  it('shows nothing where the backend says nothing about updates, as in the browser', async () => {
    const { container } = await render(UpdateButtonComponent, {
      inputs: { settings: true },
      providers: [provideMockBackend(new MockBackendTransport())],
    })

    expect(container.textContent?.trim()).toBe('')
  })
})

/** `text` as a pattern that matches it literally. */
function escape(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}
