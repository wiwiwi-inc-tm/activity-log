import type {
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
const DELIVERIES: Readonly<Record<UpdateDelivery, true>> = { inPlace: true, systemPackage: true }
const OFF_REASONS: Readonly<Record<UpdatesOff, true>> = { devProfile: true, notBundled: true }
const FAILURES: Readonly<Record<UpdateFailure, true>> = {
  offline: true,
  unavailable: true,
  badSignature: true,
  notWritable: true,
  packageManagerRefused: true,
  installUncertain: true,
  failed: true,
}

/**
 * What the desktop app says about updates: `get_update_state`, every command's answer and the
 * `update` event. Every field the dashboard reads is checked, the notes included, which come
 * unsigned from the release.
 */
export function isUpdateInfo(value: unknown): value is UpdateInfo {
  return (
    isRecord(value) &&
    typeof value['installed'] === 'string' &&
    isCount(value['revision']) &&
    isUpdateState(value['state'])
  )
}

function isUpdateState(value: unknown): value is UpdateState {
  if (!isRecord(value)) return false
  switch (value['state']) {
    case 'off':
      return isOneOf(value['reason'], OFF_REASONS)
    case 'idle': {
      const checked = value['checkedAt']
      return checked === null || typeof checked === 'string'
    }
    case 'checking':
      return isKnownOffer(value['offer'])
    case 'available':
    case 'ready':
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
    case 'failed':
      return (
        isOneOf(value['failure'], FAILURES) &&
        (value['failure'] === 'installUncertain'
          ? value['offer'] === null
          : isKnownOffer(value['offer']))
      )
    default:
      return false
  }
}

/** An offer an earlier check found, or `null` for none. */
function isKnownOffer(value: unknown): value is UpdateOffer | null {
  return value === null || isOffer(value)
}

/**
 * The release page is opened outside the app, so it must be a web link. The notes are shown as
 * text, absent where the release has none and never blank.
 */
function isOffer(value: unknown): value is UpdateOffer {
  if (!isRecord(value)) return false
  const { version, releasePage, notes } = value
  return (
    isText(version) &&
    typeof releasePage === 'string' &&
    isWebLink(releasePage) &&
    isOneOf(value['delivery'], DELIVERIES) &&
    (notes === undefined || isText(notes))
  )
}

function isText(value: unknown): value is string {
  return typeof value === 'string' && value.trim() !== ''
}

function isCount(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
}
