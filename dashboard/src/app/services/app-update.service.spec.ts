import { TestBed } from '@angular/core/testing'
import { screen } from '@testing-library/angular'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  MockBackendTransport,
  provideMockBackend,
  updateInfoOf,
  updateOffer,
} from '../testing/activity-fixtures'
import { AppUpdateService } from './app-update.service'
import { BackendFailure } from './backend/backend-failure'
import type { UpdateState } from '../generated/activity'
import { refusedAs } from './failure'
import { NoticeService } from './notice.service'

const AVAILABLE: UpdateState = { state: 'available', offer: updateOffer }
const READY: UpdateState = { state: 'ready', offer: updateOffer }

function setup(state?: UpdateState): {
  updates: AppUpdateService
  backend: MockBackendTransport
  notices: NoticeService
} {
  const backend = new MockBackendTransport()
  if (state) backend.updateInfo = updateInfoOf(state)
  TestBed.configureTestingModule({ providers: [provideMockBackend(backend)] })
  return {
    updates: TestBed.inject(AppUpdateService),
    backend,
    notices: TestBed.inject(NoticeService),
  }
}

/** Answers the open dialog with its button named `name`. */
async function answer(name: string): Promise<void> {
  await userEvent.click(await screen.findByRole('button', { name }))
  await vi.waitFor(() => expect(screen.queryByRole('button', { name })).toBeNull())
}

describe('AppUpdateService', () => {
  afterEach(() => vi.restoreAllMocks())

  it('knows nothing where the backend says nothing, as in the browser', () => {
    const { updates } = setup()

    expect(updates.info()).toBeNull()
    expect(updates.step()).toBeNull()
  })

  it('offers a step only where there is something to do', () => {
    const { updates, backend } = setup({ state: 'checking', offer: updateOffer })
    expect(updates.step()).toBeNull()
    expect(updates.canCheck()).toBe(false)

    backend.pushUpdate(updateInfoOf(AVAILABLE, 2))
    expect(updates.step()).toEqual({ kind: 'download', offer: updateOffer, retry: false })
    expect(updates.canCheck()).toBe(true)

    backend.pushUpdate(updateInfoOf({ state: 'failed', failure: 'offline', offer: updateOffer }, 3))
    expect(updates.step()).toEqual({ kind: 'download', offer: updateOffer, retry: true })

    backend.pushUpdate(updateInfoOf(READY, 4))
    expect(updates.step()).toEqual({ kind: 'install', offer: updateOffer })
    expect(updates.canCheck()).toBe(false)

    backend.pushUpdate(updateInfoOf({ state: 'failed', failure: 'offline', offer: null }, 5))
    expect(updates.step()).toBeNull()
  })

  it('never goes back to an older revision: an answer read after a higher event', async () => {
    const { updates, backend } = setup({ state: 'idle', checkedAt: null })
    backend.pushUpdate(updateInfoOf(AVAILABLE, 5))
    // The check answers with a state older than the event already shown.
    backend.updateInfo = updateInfoOf({ state: 'idle', checkedAt: null }, 3)

    await updates.check()

    expect(updates.info()?.revision).toBe(5)
    expect(updates.info()?.state.state).toBe('available')
  })

  it('shows the download’s progress, unknown without a total', () => {
    const { updates, backend } = setup()

    backend.pushUpdate(
      updateInfoOf({ state: 'downloading', offer: updateOffer, receivedBytes: 1, totalBytes: 4 }, 1)
    )
    expect(updates.working()).toBe(true)
    expect(updates.percent()).toBe(25)

    backend.pushUpdate(
      updateInfoOf(
        { state: 'downloading', offer: updateOffer, receivedBytes: 1, totalBytes: null },
        2
      )
    )
    expect(updates.percent()).toBeNull()
  })

  it('downloads once the notes’ Download is chosen, and nothing on Not now', async () => {
    const { updates, backend } = setup(AVAILABLE)

    const declined = updates.showOffer(updateOffer)
    await answer('Not now')
    await declined
    expect(backend.updateCalls).toEqual([])

    const accepted = updates.showOffer(updateOffer)
    await answer('Download')
    await accepted
    expect(backend.updateCalls).toEqual([{ command: 'download', version: '1.4.0' }])
    expect(updates.info()?.state.state).toBe('downloading')
  })

  it('installs once the install is confirmed, and Cancel keeps the update ready', async () => {
    const { updates, backend } = setup(READY)

    const cancelled = updates.confirmInstall(updateOffer)
    await answer('Cancel')
    await cancelled
    expect(backend.updateCalls).toEqual([])
    expect(updates.info()?.state.state).toBe('ready')

    const confirmed = updates.confirmInstall(updateOffer)
    await answer('Update and restart')
    await confirmed
    expect(backend.updateCalls).toEqual([{ command: 'install', version: '1.4.0' }])
    expect(updates.info()?.state.state).toBe('installing')
  })

  it('asks for the system password only for a system package', async () => {
    const { updates } = setup(READY)

    void updates.confirmInstall({ ...updateOffer, delivery: 'systemPackage' })

    expect((await screen.findByRole('alertdialog')).textContent).toContain(
      'Your system will ask for your password.'
    )
  })

  it('shows a refused download as an update notice, by its kind', async () => {
    const { updates, backend, notices } = setup(AVAILABLE)
    backend.updateError = new BackendFailure('conflict', 'Another version is on offer now')

    await updates.download('1.4.0')

    const notice = notices.current()
    expect(notice?.origin).toBe('update')
    expect(notice !== null && 'failure' in notice && refusedAs(notice.failure, 'conflict')).toBe(
      true
    )
  })

  it('keeps a failed check as state only: no notice', () => {
    const { updates, backend, notices } = setup()

    backend.pushUpdate(updateInfoOf({ state: 'failed', failure: 'offline', offer: null }, 1))

    expect(updates.info()?.state.state).toBe('failed')
    expect(notices.current()).toBeNull()
  })

  it('keeps a refused check command out of the notices, for General to show, until the next check', async () => {
    const { updates, backend, notices } = setup({ state: 'idle', checkedAt: null })
    backend.updateError = new BackendFailure('internal', 'The updater is not running')

    await updates.check()

    expect(notices.current()).toBeNull()
    const refusal = updates.checkRefusal()
    expect(refusal !== null && refusedAs(refusal, 'internal')).toBe(true)

    backend.updateError = null
    await updates.check()
    expect(updates.checkRefusal()).toBeNull()
  })

  it('logs a refused follow and runs on', async () => {
    const backend = new MockBackendTransport()
    vi.spyOn(backend, 'followUpdates').mockRejectedValue(
      new BackendFailure('internal', 'no listener')
    )
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    TestBed.configureTestingModule({ providers: [provideMockBackend(backend)] })

    const updates = TestBed.inject(AppUpdateService)

    await vi.waitFor(() => expect(warn).toHaveBeenCalledOnce())
    expect(updates.info()).toBeNull()
  })
})
