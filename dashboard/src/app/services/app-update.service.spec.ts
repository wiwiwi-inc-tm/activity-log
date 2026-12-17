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
import { ActivityBackendClient } from './backend/backend-client'
import { BackendFailure } from './backend/backend-failure'
import type { UpdateInfo, UpdateState } from '../generated/activity'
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
  afterEach(() => {
    TestBed.resetTestingModule()
    vi.useRealTimers()
    vi.restoreAllMocks()
  })

  it('knows nothing where the backend says nothing, as in the browser', () => {
    const { updates } = setup()

    expect(updates.info()).toBeNull()
    expect(updates.step()).toBeNull()
  })

  it('offers a step only where there is something to do', async () => {
    const { updates, backend } = setup({ state: 'checking', offer: updateOffer })
    await vi.waitFor(() => expect(updates.info()?.state.state).toBe('checking'))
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
    await vi.waitFor(() => expect(updates.info()?.state.state).toBe('idle'))
    backend.pushUpdate(updateInfoOf(AVAILABLE, 5))
    // The check answers with a state older than the event already shown.
    backend.updateInfo = updateInfoOf({ state: 'idle', checkedAt: null }, 3)

    await updates.check()

    expect(updates.info()?.revision).toBe(5)
    expect(updates.info()?.state.state).toBe('available')
  })

  it('shows the download’s progress, unknown without a total', async () => {
    const { updates, backend } = setup({ state: 'idle', checkedAt: null })
    await vi.waitFor(() => expect(updates.info()?.state.state).toBe('idle'))

    backend.pushUpdate(
      updateInfoOf({ state: 'downloading', offer: updateOffer, receivedBytes: 1, totalBytes: 4 }, 2)
    )
    expect(updates.working()).toBe(true)
    expect(updates.percent()).toBe(25)

    backend.pushUpdate(
      updateInfoOf(
        { state: 'downloading', offer: updateOffer, receivedBytes: 1, totalBytes: null },
        3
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

  it('keeps a failed check as state only: no notice', async () => {
    const { updates, backend, notices } = setup({ state: 'idle', checkedAt: null })
    await vi.waitFor(() => expect(updates.info()?.state.state).toBe('idle'))

    backend.pushUpdate(updateInfoOf({ state: 'failed', failure: 'offline', offer: null }, 2))

    expect(updates.info()?.state.state).toBe('failed')
    expect(notices.current()).toBeNull()
  })

  it('keeps a refused check command out of the notices, until the next check', async () => {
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

  it('keeps a refused check through a re-read but clears it on a newer offer', async () => {
    const { updates, backend } = setup({ state: 'idle', checkedAt: null })
    await vi.waitFor(() => expect(updates.info()?.state.state).toBe('idle'))
    backend.updateError = new BackendFailure('internal', 'The updater is not running')
    await updates.check()
    backend.pushUpdate(updateInfoOf({ state: 'idle', checkedAt: null }, 1))
    expect(updates.checkRefusal()).not.toBeNull()
    backend.pushUpdate(updateInfoOf(AVAILABLE, 2))
    expect(updates.checkRefusal()).toBeNull()
  })

  function desktop(): MockBackendTransport {
    const backend = new MockBackendTransport()
    backend.updateInfo = updateInfoOf({ state: 'idle', checkedAt: null })
    TestBed.configureTestingModule({ providers: [provideMockBackend(backend)] })
    return backend
  }

  it.each([2, 5])(
    'holds event %i until the first read and hands over only the higher revision',
    async revision => {
      const backend = desktop()
      let resolve!: (value: UpdateInfo) => void
      const read = vi
        .spyOn(TestBed.inject(ActivityBackendClient), 'getUpdateState')
        .mockImplementation(
          () =>
            new Promise<UpdateInfo>(done => {
              resolve = done
            })
        )
      const updates = TestBed.inject(AppUpdateService)
      await vi.waitFor(() => expect(read).toHaveBeenCalledOnce())
      backend.pushUpdate(updateInfoOf(AVAILABLE, revision))
      expect(updates.info()).toBeNull()
      window.dispatchEvent(new Event('focus'))
      window.dispatchEvent(new Event('focus'))
      expect(read).toHaveBeenCalledOnce()
      resolve(updateInfoOf(READY, 3))
      await vi.waitFor(() => expect(read).toHaveBeenCalledTimes(2))
      expect(updates.info()?.revision).toBe(Math.max(3, revision))
      backend.pushUpdate(updateInfoOf(AVAILABLE, 7))
      resolve(updateInfoOf(READY, 6))
      await Promise.resolve()
      expect(updates.info()?.revision).toBe(7)
    }
  )

  it('hands over retained events on read failure and keeps the listener', async () => {
    const backend = desktop()
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    vi.spyOn(TestBed.inject(ActivityBackendClient), 'getUpdateState').mockImplementationOnce(
      async () => {
        backend.pushUpdate(updateInfoOf(AVAILABLE, 4))
        throw new BackendFailure('internal', 'private')
      }
    )
    const updates = TestBed.inject(AppUpdateService)
    await vi.waitFor(() => expect(updates.info()?.revision).toBe(4))
    backend.pushUpdate(updateInfoOf(READY, 5))
    expect(updates.info()?.revision).toBe(5)
    expect(warn).toHaveBeenCalledOnce()
    expect(JSON.stringify(warn.mock.calls)).not.toContain('private')
  })

  it('reads after both startup failures, retries registration and reconciles on success', async () => {
    vi.useFakeTimers()
    const backend = desktop()
    vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    const listen = vi.spyOn(backend, 'openUpdateStream').mockImplementationOnce(handlers => {
      queueMicrotask(() => handlers.lost(new BackendFailure('internal', 'failed')))
      return { close: vi.fn() }
    })
    const read = vi
      .spyOn(TestBed.inject(ActivityBackendClient), 'getUpdateState')
      .mockRejectedValueOnce(new BackendFailure('unreachable', 'failed'))
    const updates = TestBed.inject(AppUpdateService)
    await vi.advanceTimersByTimeAsync(499)
    expect(read).toHaveBeenCalledOnce()
    expect(listen).toHaveBeenCalledOnce()
    backend.updateInfo = updateInfoOf(AVAILABLE, 2)
    await vi.advanceTimersByTimeAsync(1)
    expect(listen).toHaveBeenCalledTimes(2)
    expect(updates.info()?.revision).toBe(2)
    backend.pushUpdate(updateInfoOf(READY, 3))
    expect(updates.info()?.revision).toBe(3)
  })

  it.each([
    ['internal', 6],
    ['invalidRequest', 1],
  ] as const)(
    'limits %s registration attempts, keeps polling, then tears down',
    async (kind, attempts) => {
      vi.useFakeTimers()
      const backend = desktop()
      vi.spyOn(console, 'warn').mockImplementation(() => undefined)
      const listen = vi.spyOn(backend, 'openUpdateStream').mockImplementation(handlers => {
        queueMicrotask(() => handlers.lost(new BackendFailure(kind, 'failed')))
        return { close: vi.fn() }
      })
      const read = vi.spyOn(TestBed.inject(ActivityBackendClient), 'getUpdateState')
      const updates = TestBed.inject(AppUpdateService)
      await vi.advanceTimersByTimeAsync(16000)
      TestBed.tick()
      expect(listen).toHaveBeenCalledTimes(attempts)
      backend.updateInfo = updateInfoOf(AVAILABLE, 2)
      await vi.advanceTimersByTimeAsync(60000)
      expect(updates.info()?.revision).toBe(2)
      TestBed.resetTestingModule()
      const count = read.mock.calls.length
      window.dispatchEvent(new Event('focus'))
      await vi.advanceTimersByTimeAsync(60000)
      expect(read).toHaveBeenCalledTimes(count)
      expect(listen).toHaveBeenCalledTimes(attempts)
    }
  )

  it('polls for a lost offer with a working listener and ignores a read after teardown', async () => {
    vi.useFakeTimers()
    const backend = desktop()
    const client = TestBed.inject(ActivityBackendClient)
    const read = vi.spyOn(client, 'getUpdateState')
    const updates = TestBed.inject(AppUpdateService)
    await vi.advanceTimersByTimeAsync(0)
    TestBed.tick()
    backend.updateInfo = updateInfoOf(AVAILABLE, 2)
    await vi.advanceTimersByTimeAsync(59999)
    expect(read).toHaveBeenCalledOnce()
    await vi.advanceTimersByTimeAsync(1)
    expect(read).toHaveBeenCalledTimes(2)
    expect(updates.info()?.revision).toBe(2)
    let resolve!: (value: UpdateInfo) => void
    read.mockImplementationOnce(
      () =>
        new Promise<UpdateInfo>(done => {
          resolve = done
        })
    )
    window.dispatchEvent(new Event('focus'))
    expect(resolve).toBeDefined()
    TestBed.resetTestingModule()
    resolve(updateInfoOf(READY, 3))
    backend.pushUpdate(updateInfoOf(READY, 4))
    await vi.advanceTimersByTimeAsync(60000)
    expect(updates.info()?.revision).toBe(2)
  })

  it('shows events despite a stalled first read without starting a second read', async () => {
    vi.useFakeTimers()
    const backend = desktop()
    const read = vi
      .spyOn(TestBed.inject(ActivityBackendClient), 'getUpdateState')
      .mockReturnValue(new Promise<UpdateInfo>(() => undefined))
    const updates = TestBed.inject(AppUpdateService)
    await vi.advanceTimersByTimeAsync(0)
    backend.pushUpdate(updateInfoOf(AVAILABLE, 2))
    expect(updates.info()).toBeNull()
    await vi.advanceTimersByTimeAsync(2000)
    expect(updates.info()?.revision).toBe(2)
    backend.pushUpdate(updateInfoOf(READY, 3))
    expect(updates.info()?.revision).toBe(3)
    expect(read).toHaveBeenCalledOnce()
  })

  it('backs off transient read failures and reconciles on return to a visible window', async () => {
    vi.useFakeTimers()
    const backend = desktop()
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    const error = new BackendFailure('internal', 'private')
    const read = vi
      .spyOn(TestBed.inject(ActivityBackendClient), 'getUpdateState')
      .mockRejectedValueOnce(error)
      .mockRejectedValueOnce(error)
    const updates = TestBed.inject(AppUpdateService)
    await vi.advanceTimersByTimeAsync(0)
    TestBed.tick()
    await vi.advanceTimersByTimeAsync(3999)
    expect(read).toHaveBeenCalledOnce()
    await vi.advanceTimersByTimeAsync(1)
    TestBed.tick()
    await vi.advanceTimersByTimeAsync(7999)
    expect(read).toHaveBeenCalledTimes(2)
    await vi.advanceTimersByTimeAsync(1)
    expect(updates.info()?.revision).toBe(1)
    expect(warn).toHaveBeenCalledOnce()
    backend.updateInfo = updateInfoOf(AVAILABLE, 2)
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
    document.dispatchEvent(new Event('visibilitychange'))
    expect(read).toHaveBeenCalledTimes(3)
    visibility.mockReturnValue('visible')
    document.dispatchEvent(new Event('visibilitychange'))
    await vi.advanceTimersByTimeAsync(0)
    expect(updates.info()?.revision).toBe(2)
    expect(read).toHaveBeenCalledTimes(4)
  })

  it('reschedules after a delayed read and a busy event, then releases the timer', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    const backend = desktop()
    let resolve!: (value: UpdateInfo) => void
    const read = vi
      .spyOn(TestBed.inject(ActivityBackendClient), 'getUpdateState')
      .mockImplementationOnce(
        () =>
          new Promise<UpdateInfo>(done => {
            resolve = done
          })
      )
    const updates = TestBed.inject(AppUpdateService)
    await vi.advanceTimersByTimeAsync(5000)
    expect(read).toHaveBeenCalledOnce()
    resolve(updateInfoOf(AVAILABLE, 2))
    await vi.advanceTimersByTimeAsync(0)
    TestBed.tick()
    await vi.advanceTimersByTimeAsync(3000)
    expect(read).toHaveBeenCalledOnce()
    backend.pushUpdate(updateInfoOf({ state: 'checking', offer: updateOffer }, 3))
    TestBed.tick()
    backend.updateInfo = updateInfoOf(AVAILABLE, 4)
    await vi.advanceTimersByTimeAsync(1999)
    expect(read).toHaveBeenCalledOnce()
    await vi.advanceTimersByTimeAsync(1)
    expect(updates.info()?.revision).toBe(4)
    TestBed.tick()
    await vi.advanceTimersByTimeAsync(59999)
    expect(read).toHaveBeenCalledTimes(2)
    expect(vi.getTimerCount()).toBe(1)
    TestBed.resetTestingModule()
    expect(vi.getTimerCount()).toBe(0)
  })

  it('cancels a pending registration retry on teardown', async () => {
    vi.useFakeTimers()
    const backend = desktop()
    vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    const listen = vi.spyOn(backend, 'openUpdateStream').mockImplementationOnce(handlers => {
      queueMicrotask(() => handlers.lost(new BackendFailure('internal', 'failed')))
      return { close: vi.fn() }
    })
    const updates = TestBed.inject(AppUpdateService)
    await vi.advanceTimersByTimeAsync(499)
    expect(updates.info()?.revision).toBe(1)
    TestBed.resetTestingModule()
    await vi.advanceTimersByTimeAsync(60000)
    expect(listen).toHaveBeenCalledOnce()
  })

  it('stops refused reads but continues to accept events', async () => {
    vi.useFakeTimers()
    const backend = desktop()
    vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    const read = vi
      .spyOn(TestBed.inject(ActivityBackendClient), 'getUpdateState')
      .mockRejectedValue(new BackendFailure('invalidRequest', 'refused'))
    const updates = TestBed.inject(AppUpdateService)
    await vi.advanceTimersByTimeAsync(0)
    TestBed.tick()
    window.dispatchEvent(new Event('focus'))
    await vi.advanceTimersByTimeAsync(60000)
    expect(read).toHaveBeenCalledOnce()
    backend.pushUpdate(updateInfoOf(AVAILABLE, 2))
    expect(updates.info()?.revision).toBe(2)
  })

  it('recovers a dropped busy completion, stays uncertain across stale replies and reload', async () => {
    vi.useFakeTimers()
    const backend = desktop()
    backend.updateInfo = updateInfoOf({ state: 'installing', offer: updateOffer }, 4)
    const read = vi.spyOn(TestBed.inject(ActivityBackendClient), 'getUpdateState')
    const updates = TestBed.inject(AppUpdateService)
    await vi.advanceTimersByTimeAsync(0)
    TestBed.tick()
    backend.updateInfo = updateInfoOf(
      { state: 'failed', failure: 'installUncertain', offer: null },
      5
    )
    await vi.advanceTimersByTimeAsync(1999)
    expect(read).toHaveBeenCalledOnce()
    await vi.advanceTimersByTimeAsync(1)
    expect(read).toHaveBeenCalledTimes(2)
    expect(updates.installUncertain()).toBe(true)
    expect(updates.canCheck()).toBe(false)
    expect(updates.working()).toBe(false)
    expect(updates.step()).toBeNull()
    backend.pushUpdate(updateInfoOf(READY, 4))
    await updates.check()
    expect(updates.info()?.revision).toBe(5)
    expect(backend.updateCalls).toEqual([])
    TestBed.resetTestingModule()
    const reloaded = desktop()
    reloaded.updateInfo = updates.info()
    const current = TestBed.inject(AppUpdateService)
    await vi.advanceTimersByTimeAsync(0)
    expect(current.installUncertain()).toBe(true)
  })

  it('reconciles an accepted install with a lost reply and never sends it again', async () => {
    const backend = desktop()
    backend.updateInfo = updateInfoOf(READY)
    const client = TestBed.inject(ActivityBackendClient)
    const install = vi.spyOn(client, 'installUpdate').mockImplementation(async () => {
      backend.updateInfo = updateInfoOf(
        { state: 'failed', failure: 'installUncertain', offer: null },
        3
      )
      throw new BackendFailure('unreachable', 'lost')
    })
    const updates = TestBed.inject(AppUpdateService)
    await vi.waitFor(() => expect(updates.step()?.kind).toBe('install'))
    const confirmed = updates.confirmInstall(updateOffer)
    await answer('Update and restart')
    await confirmed
    await vi.waitFor(() => expect(updates.installUncertain()).toBe(true))
    window.dispatchEvent(new Event('focus'))
    expect(install).toHaveBeenCalledOnce()
  })
})
