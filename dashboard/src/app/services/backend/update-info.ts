import type {
  InstallUpdateAnswer,
  UpdateDelivery,
  UpdateFailure,
  UpdateInfo,
  UpdateOffer,
  UpdateState,
  UpdatesOff,
} from '../../generated/activity'
import { isWebLink } from '../../utils/text-links'
import { isOneOf, isRecord } from './runtime-message'

// Every value of each union, typed by it, so a new one is a compile error until it is read.
const DELIVERIES: Readonly<Record<UpdateDelivery, true>> = {
  inPlace: true,
  systemPackage: true,
  releasePage: true,
}
const OFF_REASONS: Readonly<Record<UpdatesOff, true>> = { devProfile: true, notBundled: true }
const FAILURES: Readonly<Record<UpdateFailure, true>> = {
  offline: true,
  timedOut: true,
  busy: true,
  noRelease: true,
  badManifest: true,
  missingAsset: true,
  tooLarge: true,
  unexpectedLocation: true,
  badSignature: true,
  notWritable: true,
  packageManagerRefused: true,
  installFailed: true,
  failed: true,
}
const OUTCOMES: Readonly<Record<InstallUpdateAnswer['outcome'], true>> = {
  started: true,
  cancelled: true,
}

/** What the desktop app says about updates (`get_update_state`, the `update` event, an answer). */
export function isUpdateInfo(value: unknown): value is UpdateInfo {
  return (
    isRecord(value) &&
    typeof value['installed'] === 'string' &&
    isCount(value['revision']) &&
    isUpdateState(value['state'])
  )
}

/** What `install_update` answers: whether the download started, and the state it left. */
export function isInstallUpdateAnswer(value: unknown): value is InstallUpdateAnswer {
  return isRecord(value) && isOneOf(value['outcome'], OUTCOMES) && isUpdateInfo(value['info'])
}

function isUpdateState(value: unknown): value is UpdateState {
  if (!isRecord(value)) return false
  switch (value['state']) {
    case 'off':
      return isOneOf(value['reason'], OFF_REASONS)
    case 'checking':
      return isKnownOffer(value['offer'])
    case 'upToDate':
      return typeof value['checkedAt'] === 'string'
    case 'available':
      return isOffer(value['offer']) && typeof value['checkedAt'] === 'string'
    case 'checkFailed':
      return (
        isOneOf(value['failure'], FAILURES) &&
        isKnownOffer(value['offer']) &&
        typeof value['at'] === 'string'
      )
    case 'confirming':
    case 'installing':
      return isOffer(value['offer'])
    case 'downloading': {
      const total = value['totalBytes']
      return (
        isOffer(value['offer']) &&
        isCount(value['receivedBytes']) &&
        (total === null || isCount(total))
      )
    }
    case 'installFailed':
      return isOneOf(value['failure'], FAILURES) && isOffer(value['offer'])
    default:
      return false
  }
}

/** An offer an earlier check found, or `null` for none. */
function isKnownOffer(value: unknown): value is UpdateOffer | null {
  return value === null || isOffer(value)
}

/** The release page is opened outside the app, so it must be a web link. */
function isOffer(value: unknown): value is UpdateOffer {
  if (!isRecord(value)) return false
  const page = value['releasePage']
  return (
    typeof value['version'] === 'string' &&
    typeof page === 'string' &&
    isWebLink(page) &&
    isOneOf(value['delivery'], DELIVERIES)
  )
}

function isCount(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
}
