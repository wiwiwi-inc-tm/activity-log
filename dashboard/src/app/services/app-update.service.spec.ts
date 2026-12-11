import { TestBed } from '@angular/core/testing'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { UpdateState } from '../generated/activity'
import {
  MockBackendTransport,
  provideMockBackend,
  updateInfoOf,
  updateOffer,
} from '../testing/activity-fixtures'
import { AppUpdateService } from './app-update.service'
import { BackendFailure } from './backend/backend-failure'
import { refusedAs } from './failure'
import { NoticeService } from './notice.service'

const AT = '2026-12-11T09:00:00Z'
const AVAILABLE: UpdateState = { state: 'available', offer: updateOffer, checkedAt: AT }

function setup(backend = new MockBackendTransport()): {
  updates: AppUpdateService
  backend: MockBackendTransport
  notices: NoticeService
} {
  TestBed.configureTestingModule({ providers: [provideMockBackend(backend)] })
  return {
    updates: TestBed.inject(AppUpdateService),
    backend,
    notices: TestBed.inject(NoticeService),
  }
}

describe('AppUpdateService', () => {
  afterEach(() => vi.restoreAllMocks())

  it('knows nothing where the backend says nothing, as in the browser', () => {
    const { updates } = setup()

    expect(updates.info()).toBeNull()
    expect(updates.offer()).toBeNull()
  })

  it('follows what the desktop app says, and the offer it carries', () => {
    const backend = new MockBackendTransport()
    backend.updateInfo = updateInfoOf({ state: 'checking', offer: null }, 1)
    const { updates } = setup(backend)
    expect(updates.offer()).toBeNull()
    expect(updates.busy()).toBe(true)

    backend.pushUpdate(updateInfoOf(AVAILABLE, 2))

    expect(updates.offer()).toEqual(updateOffer)
    expect(updates.busy()).toBe(false)
  })

  it('never goes back to an older revision: an answer read after a higher event', async () => {
    const backend = new MockBackendTransport()
    backend.updateInfo = updateInfoOf({ state: 'upToDate', checkedAt: AT }, 4)
    const { updates } = setup(backend)
    backend.pushUpdate(updateInfoOf(AVAILABLE, 5))
    // The check answers with the state it settled at, older than the event already shown.
    backend.updateInfo = updateInfoOf({ state: 'upToDate', checkedAt: AT }, 4)

    await updates.check()

    expect(updates.info()?.revision).toBe(5)
    expect(updates.info()?.state.state).toBe('available')
  })

  it('shows the download’s progress, unknown without a total', () => {
    const backend = new MockBackendTransport()
    const { updates } = setup(backend)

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

  it('installs the offered version, and shows nothing when the user chose not now', async () => {
    const backend = new MockBackendTransport()
    backend.updateInfo = updateInfoOf(AVAILABLE, 1)
    backend.installOutcome = 'cancelled'
    const { updates, notices } = setup(backend)

    await updates.update(updateOffer)

    expect(backend.requests).toContainEqual({ version: '1.4.0' })
    expect(notices.current()).toBeNull()
  })

  it('opens the release page where this copy cannot update itself, and installs nothing', async () => {
    const backend = new MockBackendTransport()
    const { updates } = setup(backend)
    const offer = { ...updateOffer, delivery: 'releasePage' as const }

    await updates.update(offer)

    expect(backend.openedUrls).toEqual([offer.releasePage])
    expect(backend.requests).toEqual([])
  })

  it('shows a refused install as an update notice, by its kind', async () => {
    const backend = new MockBackendTransport()
    backend.updateInfo = updateInfoOf(AVAILABLE, 1)
    backend.updateError = new BackendFailure('conflict', 'Another version is on offer now')
    const { updates, notices } = setup(backend)

    await updates.install('1.4.0')

    const notice = notices.current()
    expect(notice?.origin).toBe('update')
    expect(notice !== null && 'failure' in notice && refusedAs(notice.failure, 'conflict')).toBe(
      true
    )
  })

  it('keeps a failed check as state only: no notice', () => {
    const backend = new MockBackendTransport()
    const { updates, notices } = setup(backend)

    backend.pushUpdate(
      updateInfoOf({ state: 'checkFailed', failure: 'offline', offer: null, at: AT }, 1)
    )

    expect(updates.info()?.state.state).toBe('checkFailed')
    expect(notices.current()).toBeNull()
  })

  it('keeps a refused check command out of the notices, for General to show, until the next check', async () => {
    const backend = new MockBackendTransport()
    backend.updateInfo = updateInfoOf({ state: 'upToDate', checkedAt: AT }, 1)
    backend.updateError = new BackendFailure('internal', 'The updater is not running')
    const { updates, notices } = setup(backend)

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

    const { updates } = setup(backend)

    await vi.waitFor(() => expect(warn).toHaveBeenCalledOnce())
    expect(updates.info()).toBeNull()
  })
})
