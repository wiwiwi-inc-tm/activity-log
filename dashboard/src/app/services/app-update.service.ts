import { DOCUMENT } from '@angular/common'
import { listener, setupSync } from '@signality/core/browser/listener'
import { BackendFailure } from './backend/backend-failure'
import type { RuntimeStream } from './backend/runtime-stream'
import { RECONNECT_DELAYS_MS } from './runtime-state/push-state-source'
import { computed, DestroyRef, effect, inject, Service, signal, type Signal } from '@angular/core'
import { MatDialog } from '@angular/material/dialog'
import { confirmAction } from '../components/confirm-dialog/confirm-dialog.component'
import { openReleaseNotes } from '../components/update/release-notes-dialog/release-notes-dialog.component'
import { installConfirmation } from '../components/update/update-text'
import { ActivityBackendClient } from './backend/backend-client'
import type { UpdateInfo, UpdateOffer, UpdateState } from '../generated/activity'
import { failureWhile, type Failure } from './failure'
import { NoticeService } from './notice.service'

const BUSY_POLL_MS = 2_000
const IDLE_POLL_MS = 60_000

function retryable(error: BackendFailure): boolean {
  return (
    error.kind === 'internal' ||
    error.kind === 'unreachable' ||
    error.kind === 'busy' ||
    error.kind === 'noData'
  )
}

/**
 * What the user can do with the update now: download the one on offer (again, after a failure),
 * which shows its notes first, or install the one downloaded, which asks first.
 */
export type UpdateStep =
  | { readonly kind: 'download'; readonly offer: UpdateOffer; readonly retry: boolean }
  | { readonly kind: 'install'; readonly offer: UpdateOffer }

/**
 * The desktop app's updates, the one owner of what the dashboard knows about them: the state the
 * desktop pushes, and the check, the download and the install the user asks for. The browser has
 * none, so `info` stays `null` there. A check that fails, also a check command the desktop app
 * refuses, is only state, shown in the Settings menu and never over the views; a download or an
 * install the user asked for that is refused is a notice.
 */
@Service()
export class AppUpdateService {
  private readonly backend = inject(ActivityBackendClient)
  private readonly notices = inject(NoticeService)
  private readonly dialogs = inject(MatDialog)
  private readonly shown = signal<UpdateInfo | null>(null)
  private readonly refusedCheck = signal<Failure | null>(null)

  private readonly delays = inject(RECONNECT_DELAYS_MS)
  private readonly readDelay = signal<number | null>(0)
  private stream: RuntimeStream | null = null
  private retry: ReturnType<typeof setTimeout> | undefined
  private attempts = 0
  private read: 'idle' | 'reading' | 'again' = 'idle'
  private initial: { kept: UpdateInfo | null } | null = { kept: null }
  private closed = false

  /** What the desktop app says now; `null` until it said anything, and in the browser. */
  readonly info: Signal<UpdateInfo | null> = this.shown.asReadonly()
  /** Why the last check the user asked for was refused, until a new check or update revision; `null` for none. */
  readonly checkRefusal: Signal<Failure | null> = this.refusedCheck.asReadonly()
  /** What the user can do with it now; `null` while nothing is to do or something runs. */
  readonly step: Signal<UpdateStep | null> = computed(() => stepOf(this.shown()?.state))
  readonly installUncertain = computed(() => {
    const state = this.shown()?.state
    return state?.state === 'failed' && state.failure === 'installUncertain'
  })
  /** Whether a check may start: none runs, and nothing downloaded waits to be installed. */
  readonly canCheck: Signal<boolean> = computed(() => {
    const state = this.shown()?.state.state
    return (
      state === 'idle' || state === 'available' || (state === 'failed' && !this.installUncertain())
    )
  })
  /** Whether the update downloads or installs, which shows as progress. */
  readonly working: Signal<boolean> = computed(() => {
    const state = this.shown()?.state.state
    return state === 'downloading' || state === 'installing'
  })
  /** How far the download is, in percent; `null` while no download with a known size runs. */
  readonly percent: Signal<number | null> = computed(() => {
    const state = this.shown()?.state
    if (state?.state !== 'downloading' || state.totalBytes === null || state.totalBytes === 0) {
      return null
    }
    return Math.min(100, (state.receivedBytes / state.totalBytes) * 100)
  })

  constructor() {
    this.open()
    if (!this.stream) {
      this.closed = true
      return
    }
    inject(DestroyRef).onDestroy(() => this.close())
    const document = inject(DOCUMENT)
    setupSync(() => {
      if (document.defaultView) listener(document.defaultView, 'focus', () => this.refresh())
      listener(document, 'visibilitychange', () => {
        if (document.visibilityState === 'visible') this.refresh()
      })
    })
    const pollDelay = computed(() => {
      const delay = this.readDelay()
      if (delay === null) return null
      const state = this.shown()?.state.state
      return Math.max(
        delay,
        !state || state === 'checking' || this.working() ? BUSY_POLL_MS : IDLE_POLL_MS
      )
    })
    // Signality's interval starts synchronously but its watcher skips the first effect run.
    // A read settling in between would leave the initial timer running at the wrong cadence.
    effect(onCleanup => {
      const ms = pollDelay()
      if (ms === null) return
      const timer = setInterval(() => {
        // A hung invoke has no cancellation API. Let events through even if the first read stalls.
        if (this.read !== 'idle') this.handOver()
        else this.refresh()
      }, ms)
      onCleanup(() => clearInterval(timer))
    })
  }

  /**
   * Checks for an update now; the state that comes of it, or why the desktop app refused the
   * check, shows where updates are.
   */
  async check(): Promise<void> {
    if (this.closed) return
    this.refusedCheck.set(null)
    try {
      this.apply(await this.backend.checkForUpdate())
    } catch (error) {
      if (this.closed) return
      this.refusedCheck.set(failureWhile('Checking for updates', error))
      this.refresh()
    }
  }

  /** Takes `step`, as the sidebar's button and the Settings menu both do. */
  take(step: UpdateStep): Promise<void> {
    return step.kind === 'download' ? this.showOffer(step.offer) : this.confirmInstall(step.offer)
  }

  /** Shows the offer's notes; Download there starts the download, Not now does nothing. */
  async showOffer(offer: UpdateOffer): Promise<void> {
    if (await openReleaseNotes(this.dialogs, offer)) await this.download(offer.version)
  }

  /** Starts downloading `version`, the one on offer; its progress comes as state. */
  async download(version: string): Promise<void> {
    await this.command('Downloading the update', () => this.backend.downloadUpdate(version))
  }

  /** Asks before installing the downloaded `offer`, which restarts the app; Cancel keeps it. */
  async confirmInstall(offer: UpdateOffer): Promise<void> {
    if (!(await confirmAction(this.dialogs, installConfirmation(offer)))) return
    await this.command('Installing the update', () => this.backend.installUpdate(offer.version))
  }

  /** Sends a command the user asked for; a refusal is a notice, since it has no place of its own. */
  private async command(action: string, send: () => Promise<UpdateInfo>): Promise<void> {
    if (this.closed) return
    this.notices.clear('update')
    try {
      this.apply(await send())
    } catch (error) {
      if (this.closed) return
      this.notices.show({ origin: 'update', failure: failureWhile(action, error) })
      this.refresh()
    }
  }

  private open(): void {
    const stream = this.backend.openUpdateStream({
      listening: () => {
        if (this.stream === stream) this.refresh()
      },
      update: info => {
        if (this.stream !== stream) return
        if (!this.initial) this.apply(info)
        else if (!this.initial.kept || info.revision > this.initial.kept.revision) {
          this.initial.kept = info
        }
      },
      lost: error => {
        if (this.stream !== stream) return
        this.stream = null
        if (!this.attempts) console.warn('Following updates failed', error.kind)
        this.refresh()
        // Each rejected registration consumes a Tauri callback. Bound attempts and keep polling.
        const delay = this.delays[this.attempts++]
        if (delay === undefined || !retryable(error)) return
        // Signality has no one-shot reconnect timer.
        this.retry = setTimeout(() => {
          if (!this.closed) this.open()
        }, delay)
      },
    })
    this.stream = stream
  }

  private close(): void {
    this.closed = true
    clearTimeout(this.retry)
    this.stream?.close()
    this.stream = null
    this.initial = null
    this.readDelay.set(null)
  }

  private refresh(): void {
    if (this.closed || this.readDelay() === null) return
    if (this.read !== 'idle') {
      this.read = 'again'
      return
    }
    this.read = 'reading'
    void this.reconcile()
  }

  private async reconcile(): Promise<void> {
    try {
      const info = await this.backend.getUpdateState()
      if (this.closed) return
      this.readDelay.set(0)
      this.handOver(info)
    } catch (error) {
      if (this.closed) return
      const failure =
        error instanceof BackendFailure
          ? error
          : new BackendFailure('internal', 'Reading updates failed', { cause: error })
      const delay = this.readDelay()
      if (!delay) console.warn('Reading updates failed', failure.kind)
      this.readDelay.set(
        retryable(failure) ? Math.min(IDLE_POLL_MS, (delay || BUSY_POLL_MS) * 2) : null
      )
      this.handOver()
    } finally {
      const again = this.read === 'again'
      this.read = 'idle'
      if (again) this.refresh()
    }
  }

  private handOver(read?: UpdateInfo): void {
    const kept = this.initial?.kept
    this.initial = null
    if (kept && (!read || kept.revision > read.revision)) this.apply(kept)
    else if (read) this.apply(read)
  }

  /** Installs `info` only past the revision shown: events, reads and answers may cross. */
  private apply(info: UpdateInfo): void {
    const shown = this.shown()
    if (this.closed || (shown && info.revision <= shown.revision)) return
    this.shown.set(info)
    if (shown) this.refusedCheck.set(null)
    if (info.state.state === 'off' || this.installUncertain()) {
      this.close()
    }
  }
}

/** What the user can do in `state`: nothing while something runs or nothing is on offer. */
function stepOf(state: UpdateState | undefined): UpdateStep | null {
  switch (state?.state) {
    case 'available':
      return { kind: 'download', offer: state.offer, retry: false }
    case 'failed':
      return state.failure === 'installUncertain' || state.offer === null
        ? null
        : { kind: 'download', offer: state.offer, retry: true }
    case 'ready':
      return { kind: 'install', offer: state.offer }
    case undefined:
    case 'off':
    case 'idle':
    case 'checking':
    case 'downloading':
    case 'installing':
      return null
  }
}
