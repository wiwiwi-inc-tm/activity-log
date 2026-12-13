import { computed, inject, Service, signal, type Signal } from '@angular/core'
import { MatDialog } from '@angular/material/dialog'
import { confirmAction } from '../components/confirm-dialog/confirm-dialog.component'
import { openReleaseNotes } from '../components/update/release-notes-dialog/release-notes-dialog.component'
import { installConfirmation } from '../components/update/update-text'
import { ActivityBackendClient } from './backend/backend-client'
import type { UpdateInfo, UpdateOffer, UpdateState } from '../generated/activity'
import { failureWhile, type Failure } from './failure'
import { NoticeService } from './notice.service'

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
 * refuses, is only state, shown in Settings › General and never over the views; a download or an
 * install the user asked for that is refused is a notice.
 */
@Service()
export class AppUpdateService {
  private readonly backend = inject(ActivityBackendClient)
  private readonly notices = inject(NoticeService)
  private readonly dialogs = inject(MatDialog)
  private readonly shown = signal<UpdateInfo | null>(null)
  private readonly refusedCheck = signal<Failure | null>(null)

  /** What the desktop app says now; `null` until it said anything, and in the browser. */
  readonly info: Signal<UpdateInfo | null> = this.shown.asReadonly()
  /** Why the last check the user asked for was refused, until the next one; `null` for none. */
  readonly checkRefusal: Signal<Failure | null> = this.refusedCheck.asReadonly()
  /** What the user can do with it now; `null` while nothing is to do or something runs. */
  readonly step: Signal<UpdateStep | null> = computed(() => stepOf(this.shown()?.state))
  /** Whether a check may start: none runs, and nothing downloaded waits to be installed. */
  readonly canCheck: Signal<boolean> = computed(() => {
    const state = this.shown()?.state.state
    return state === 'idle' || state === 'available' || state === 'failed'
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

  /** Takes `step`, as the sidebar's button and Settings › General both do. */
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
    this.notices.clear('update')
    try {
      this.apply(await send())
    } catch (error) {
      this.notices.show({ origin: 'update', failure: failureWhile(action, error) })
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

/** What the user can do in `state`: nothing while something runs or nothing is on offer. */
function stepOf(state: UpdateState | undefined): UpdateStep | null {
  switch (state?.state) {
    case 'available':
      return { kind: 'download', offer: state.offer, retry: false }
    case 'failed':
      return state.offer === null ? null : { kind: 'download', offer: state.offer, retry: true }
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
