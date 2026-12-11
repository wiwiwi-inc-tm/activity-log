import { computed, inject, Service, signal, type Signal } from '@angular/core'
import type { UpdateInfo, UpdateOffer, UpdateState } from '../generated/activity'
import { ActivityBackendClient } from './backend/backend-client'
import { failureWhile, type Failure } from './failure'
import { NoticeService } from './notice.service'

/**
 * The desktop app's updates, the one owner of what the dashboard knows about them: the state the
 * desktop pushes, and the check and the install the user asks for. The browser has none, so
 * `info` stays `null` there. A check that fails, also a check command the desktop app refuses, is
 * only state, shown in Settings › General and never over the views; an install or a release page
 * the user asked for that is refused is a notice.
 */
@Service()
export class AppUpdateService {
  private readonly backend = inject(ActivityBackendClient)
  private readonly notices = inject(NoticeService)
  private readonly shown = signal<UpdateInfo | null>(null)
  private readonly refusedCheck = signal<Failure | null>(null)

  /** What the desktop app says now; `null` until it said anything, and in the browser. */
  readonly info: Signal<UpdateInfo | null> = this.shown.asReadonly()
  /** Why the last check the user asked for was refused, until the next one; `null` for none. */
  readonly checkRefusal: Signal<Failure | null> = this.refusedCheck.asReadonly()
  /** The update on offer, while the state carries one. */
  readonly offer: Signal<UpdateOffer | null> = computed(() => offerOf(this.shown()?.state))
  /** Whether a check or an install runs, so neither can start again. */
  readonly busy: Signal<boolean> = computed(() => isBusy(this.shown()?.state))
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
    void this.follow()
  }

  /**
   * Checks for an update now; the state that comes of it, or why the desktop app refused the
   * check, shows where updates are.
   */
  async check(): Promise<void> {
    this.refusedCheck.set(null)
    try {
      this.apply(await this.backend.checkForUpdate())
    } catch (error) {
      this.refusedCheck.set(failureWhile('Checking for updates', error))
    }
  }

  /**
   * Takes `offer`: installs it, or opens its release page where this copy cannot update itself.
   * The sidebar's button and Settings › General do the same.
   */
  update(offer: UpdateOffer): Promise<void> {
    return offer.delivery === 'releasePage'
      ? this.openReleasePage(offer)
      : this.install(offer.version)
  }

  /**
   * Asks the desktop app to install `version`, the one on offer. It asks the user in a native
   * dialog first; choosing not now shows nothing here.
   */
  async install(version: string): Promise<void> {
    this.notices.clear('update')
    try {
      this.apply((await this.backend.installUpdate(version)).info)
    } catch (error) {
      this.notices.show({ origin: 'update', failure: failureWhile('Updating Activity Log', error) })
    }
  }

  /** Opens the offer's release page, where this copy of the app cannot update itself. */
  private async openReleasePage(offer: UpdateOffer): Promise<void> {
    this.notices.clear('update')
    try {
      await this.backend.openUrl(offer.releasePage)
    } catch (error) {
      this.notices.show({
        origin: 'update',
        failure: failureWhile('Opening the release page', error),
      })
    }
  }

  /** Never rejects: without updates the app runs on, and the log says why. */
  private async follow(): Promise<void> {
    try {
      await this.backend.followUpdates(info => this.apply(info))
    } catch (error) {
      const failed = failureWhile('Following updates', error)
      console.warn(failed.message, failed.cause)
    }
  }

  /** Installs `info` only past the revision shown: events, reads and answers may cross. */
  private apply(info: UpdateInfo): void {
    const shown = this.shown()
    if (shown === null || info.revision > shown.revision) this.shown.set(info)
  }
}

/** The update a state carries, found by an earlier check or this one. */
function offerOf(state: UpdateState | undefined): UpdateOffer | null {
  switch (state?.state) {
    case undefined:
    case 'off':
    case 'upToDate':
      return null
    case 'checking':
    case 'checkFailed':
    case 'available':
    case 'confirming':
    case 'downloading':
    case 'installing':
    case 'installFailed':
      return state.offer
  }
}

function isBusy(state: UpdateState | undefined): boolean {
  switch (state?.state) {
    case 'checking':
    case 'confirming':
    case 'downloading':
    case 'installing':
      return true
    case undefined:
    case 'off':
    case 'upToDate':
    case 'available':
    case 'checkFailed':
    case 'installFailed':
      return false
  }
}
