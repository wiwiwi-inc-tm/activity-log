import type { ConfirmDialogData } from '../confirm-dialog/confirm-dialog.component'
import type { UpdateFailure, UpdateOffer, UpdateState, UpdatesOff } from '../../generated/activity'
import type { UpdateStep } from '../../services/app-update.service'

/** Why a check, a download or an install failed, by its kind: one sentence each, for people. */
export const UPDATE_FAILURE_TEXT: Readonly<Record<UpdateFailure, string>> = {
  offline: "Activity Log couldn't reach GitHub. Check your internet connection.",
  unavailable: "GitHub didn't hand over the update. Try again later.",
  badSignature: "The update's signature didn't match, so it was refused.",
  notWritable: "Activity Log can't replace itself where it's installed.",
  packageManagerRefused:
    "Your system didn't install the update. The password prompt was cancelled or refused, or the package manager failed.",
  installUncertain:
    'The installer may still be running. Verify its status and the installed version. Further updates are blocked in this session.',
  failed: 'Open Settings › Logs for details.',
}

/** Why this copy of the app never updates itself. */
export const UPDATES_OFF_TEXT: Readonly<Record<UpdatesOff, string>> = {
  devProfile: 'Updates are off in a development build.',
  notBundled: "This copy of Activity Log wasn't installed from a release, so it doesn't update.",
}

/** Settings › General's line about updates: where they stand now. */
export function updateStatusText(state: UpdateState): string {
  switch (state.state) {
    case 'off':
      return UPDATES_OFF_TEXT[state.reason]
    case 'idle':
      return state.checkedAt === null
        ? "Activity Log hasn't checked for updates yet."
        : "You're on the latest version."
    case 'checking':
      return 'Checking for updates…'
    case 'available':
      return `Activity Log ${state.offer.version} is available.`
    case 'downloading':
      return `Downloading Activity Log ${state.offer.version}…`
    case 'ready':
      return `Activity Log ${state.offer.version} is downloaded and ready to install.`
    case 'installing':
      return `Installing Activity Log ${state.offer.version}…`
    case 'failed':
      if (state.failure === 'installUncertain') return UPDATE_FAILURE_TEXT.installUncertain
      return state.offer === null
        ? `The check for updates failed. ${UPDATE_FAILURE_TEXT[state.failure]}`
        : `The update to Activity Log ${state.offer.version} didn't finish. ${UPDATE_FAILURE_TEXT[state.failure]}`
  }
}

/** The update button's name and tooltip; `null` when there is no offer or warning. */
export function updateButtonText(state: UpdateState): string | null {
  switch (state.state) {
    case 'off':
    case 'idle':
      return null
    case 'checking':
      return state.offer === null ? null : updateAvailableText(state.offer.version)
    case 'available':
      return updateAvailableText(state.offer.version)
    case 'downloading':
      return `Downloading Activity Log ${state.offer.version}`
    case 'ready':
      return `Install Activity Log ${state.offer.version}`
    case 'installing':
      return `Installing Activity Log ${state.offer.version}`
    case 'failed':
      if (state.failure === 'installUncertain')
        return 'Update status uncertain. The installer may still be running.'
      return state.offer === null
        ? null
        : `The update to Activity Log ${state.offer.version} didn't finish. ${UPDATE_FAILURE_TEXT[state.failure]}`
  }
}

/** Settings › General's button for what can be done now. */
export function updateStepLabel(step: UpdateStep): string {
  switch (step.kind) {
    case 'download':
      return step.retry ? 'Try again…' : 'Download…'
    case 'install':
      return 'Install and restart…'
  }
}

/** The in-app question before installing; the confirm label is agreed text. */
export function installConfirmation(offer: UpdateOffer): ConfirmDialogData {
  const password =
    offer.delivery === 'systemPackage' ? ' Your system will ask for your password.' : ''
  return {
    title: `Install Activity Log ${offer.version}?`,
    message: `Activity Log restarts to finish. Your settings, sources and cached activity stay.${password}`,
    confirmLabel: 'Update and restart',
  }
}

/** Agreed text: the update button's tooltip while an update waits. */
function updateAvailableText(version: string): string {
  return `Update available: Activity Log ${version}`
}
