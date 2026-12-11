import type { UpdateFailure, UpdateState, UpdatesOff } from '../../generated/activity'

/** The native dialog's confirm button, which the card's offer names too (agreed text). */
export const UPDATE_AND_RESTART = 'Update and restart'

/** Why an update check or install failed, by its kind: one sentence each, for people. */
export const UPDATE_FAILURE_TEXT: Readonly<Record<UpdateFailure, string>> = {
  offline: "Activity Log couldn't reach GitHub. Check your internet connection.",
  timedOut: "GitHub didn't answer in time. Try again later.",
  busy: 'GitHub is busy right now. Try again later.',
  noRelease: 'No release with updates is published yet.',
  badManifest: "The published update information couldn't be read.",
  missingAsset: 'The latest release has no update for this system.',
  tooLarge: 'The update is larger than Activity Log accepts, so it was refused.',
  unexpectedLocation: 'The update came from an unexpected address, so it was refused.',
  badSignature: "The update's signature didn't match, so it was refused.",
  notWritable: "Activity Log can't replace itself where it's installed.",
  packageManagerRefused:
    "Your system didn't install the update. The password prompt was cancelled or refused, or the package manager failed.",
  installFailed: "The update couldn't be installed. The Logs pane says why.",
  failed: 'Something went wrong. The Logs pane says what.',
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
    case 'checking':
      return 'Checking for updates…'
    case 'upToDate':
      return "You're on the latest version."
    case 'available':
      return `Activity Log ${state.offer.version} is available.`
    case 'checkFailed':
      return `The check for updates failed. ${UPDATE_FAILURE_TEXT[state.failure]}`
    case 'confirming':
      return `Confirm the update to Activity Log ${state.offer.version} in the dialog.`
    case 'downloading':
      return `Downloading Activity Log ${state.offer.version}…`
    case 'installing':
      return `Installing Activity Log ${state.offer.version}…`
    case 'installFailed':
      return `Activity Log ${state.offer.version} wasn't installed. ${UPDATE_FAILURE_TEXT[state.failure]}`
  }
}

/** The update button's name and tooltip, while the state carries an offer. */
export function updateButtonText(state: UpdateState): string | null {
  switch (state.state) {
    case 'off':
    case 'upToDate':
      return null
    case 'checking':
    case 'checkFailed':
      return state.offer === null ? null : updateAvailableText(state.offer.version)
    case 'available':
    case 'confirming':
      return updateAvailableText(state.offer.version)
    case 'downloading':
      return `Downloading Activity Log ${state.offer.version}`
    case 'installing':
      return `Installing Activity Log ${state.offer.version}`
    case 'installFailed':
      return `Activity Log ${state.offer.version} wasn't installed. ${UPDATE_FAILURE_TEXT[state.failure]}`
  }
}

/** Agreed text: the update button's tooltip while an update waits. */
function updateAvailableText(version: string): string {
  return `Update available: Activity Log ${version}`
}
