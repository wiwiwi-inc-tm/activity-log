import type {
  ActivityState,
  ActivityUpdate,
  CalendarFeedGuide,
  CalendarFeedService,
  CollectAnswer,
  ConnectionCount,
  ConnectionId,
  IncompleteConnection,
  IncompleteReason,
  KeyFileReason,
  LocalApp,
  NoStoreReason,
  OsStoreState,
  ProviderInfo,
  ProviderFixAction,
  ProvidersUpdate,
  RuntimePing,
  RuntimeState,
  SecretStoreInfo,
  SystemSettingsPane,
  WebFixAction,
} from '../../generated/activity'
import { connectionKey, isSource } from '../../providers/connection'
import { isWebLink } from '../../utils/text-links'
import type { RuntimeEventName, RuntimeMessage } from './runtime-stream'

/**
 * Reads what a transport received for `event` as its message, or `null` when it does not have
 * that event's shape: the stamp (epoch, authority, a safe integer revision), the discriminant,
 * the payload a reader takes apart, and a pair's two parts of one epoch and authority. Small on
 * purpose: it checks what the coordinator and the views read first (each source's connection,
 * label, status and usable, a log's range, pending and incomplete connections, and counts).
 * Both transports use it, the desktop's handshake read included.
 */
export function decodeRuntimeMessage(
  event: RuntimeEventName,
  payload: unknown
): RuntimeMessage | null {
  switch (event) {
    case 'state':
      return isRuntimeState(payload) ? { event, payload } : null
    case 'activity':
      return isActivityUpdate(payload) ? { event, payload } : null
    case 'providers':
      return isProvidersUpdate(payload) ? { event, payload } : null
  }
}

/** Whether `payload` is the `ping` the event stream sends while nothing changes. */
export function isRuntimePing(payload: unknown): payload is RuntimePing {
  return isRecord(payload) && typeof payload['epoch'] === 'string'
}

/** Every activity kind, so a new one in the generated union does not compile here unread. */
const ACTIVITY_KINDS: Readonly<Record<ActivityState['kind'], true>> = {
  empty: true,
  running: true,
  ready: true,
  failed: true,
}

export function isRecord(value: unknown): value is Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function hasStamp(value: Readonly<Record<string, unknown>>): boolean {
  const revision = value['revision']
  return (
    typeof value['epoch'] === 'string' &&
    typeof value['authority'] === 'string' &&
    typeof revision === 'number' &&
    Number.isSafeInteger(revision) &&
    revision >= 0
  )
}

/** A connection of a source this dashboard knows: an unknown one would have no adapter. */
function isConnectionId(value: unknown): value is ConnectionId {
  if (!isRecord(value)) return false
  const source = value['source']
  return typeof source === 'string' && isSource(source) && typeof value['name'] === 'string'
}

/**
 * What the views read of a source before anything else: who it is, whether it is usable and
 * whether it can be checked again.
 */
function isProviderInfo(value: unknown): value is ProviderInfo {
  if (!isRecord(value)) return false
  return (
    isConnectionId(value['connection']) &&
    typeof value['label'] === 'string' &&
    typeof value['status'] === 'string' &&
    typeof value['usable'] === 'boolean' &&
    typeof value['recheckable'] === 'boolean' &&
    (value['fixAction'] === undefined || isProviderFixAction(value['fixAction']))
  )
}

const SYSTEM_SETTINGS_PANES: Readonly<Record<SystemSettingsPane, true>> = {
  automation: true,
  filesAndFolders: true,
}

const LOCAL_APPS: Readonly<Record<LocalApp, true>> = { outlook: true }

function isProviderFixAction(value: unknown): value is ProviderFixAction {
  if (!isRecord(value)) return false
  switch (value['kind']) {
    case 'web':
      return isWebFixAction(value['action'])
    case 'local': {
      const target = value['target']
      if (!isRecord(target)) return false
      switch (target['kind']) {
        case 'systemSettings':
          return isOneOf(target['pane'], SYSTEM_SETTINGS_PANES)
        case 'openApp':
          return isOneOf(target['app'], LOCAL_APPS)
        default:
          return false
      }
    }
    default:
      return false
  }
}

export function isWebFixAction(value: unknown): value is WebFixAction {
  if (!isRecord(value)) return false
  switch (value['kind']) {
    case 'createToken':
      return (
        typeof value['instructions'] === 'string' &&
        isWebUrl(value['url']) &&
        (value['classicUrl'] === undefined || isWebUrl(value['classicUrl']))
      )
    case 'feedHelp':
      return (
        isListOf(value['guides'], isCalendarFeedGuide) &&
        (value['recovery'] === undefined || typeof value['recovery'] === 'string')
      )
    default:
      return false
  }
}

const FEED_SERVICES: Readonly<Record<CalendarFeedService, true>> = {
  outlookWork: true,
  outlookCom: true,
  googleCalendar: true,
  iCloud: true,
  fastmail: true,
}

function isCalendarFeedGuide(value: unknown): value is CalendarFeedGuide {
  return (
    isRecord(value) &&
    isOneOf(value['service'], FEED_SERVICES) &&
    typeof value['label'] === 'string' &&
    typeof value['instructions'] === 'string' &&
    (value['url'] === undefined || isWebUrl(value['url']))
  )
}

function isWebUrl(value: unknown): value is string {
  if (typeof value !== 'string' || !isWebLink(value)) return false
  const url = new URL(value)
  return url.username === '' && url.password === ''
}

function isConnectionCount(value: unknown): value is ConnectionCount {
  return (
    isRecord(value) && isConnectionId(value['connection']) && typeof value['count'] === 'number'
  )
}

const INCOMPLETE_REASONS: Readonly<Record<IncompleteReason, true>> = {
  partialResponse: true,
  accessRestricted: true,
  sourceLimit: true,
  unreadable: true,
}

function isIncompleteConnection(value: unknown): value is IncompleteConnection {
  if (!isRecord(value) || !isConnectionId(value['connection'])) return false
  const reasons = value['reasons']
  return (
    value['connection'].name.trim().length > 0 &&
    Array.isArray(reasons) &&
    reasons.length > 0 &&
    reasons.every(reason => isOneOf(reason, INCOMPLETE_REASONS)) &&
    new Set(reasons).size === reasons.length
  )
}

function isIncompleteList(value: unknown): boolean {
  return (
    isListOf(value, isIncompleteConnection) &&
    new Set(value.map(item => connectionKey(item.connection))).size === value.length
  )
}

function isListOf<T>(value: unknown, item: (value: unknown) => value is T): value is T[] {
  return Array.isArray(value) && value.every(entry => item(entry))
}

/**
 * Whether an entry is fit for what the views take apart first: a Git entry's kind (`type`;
 * none from an older server, read as a commit, as the backend reads it) and that kind's own
 * fields. Other kinds are their adapters' to read.
 */
function isEntryRead(value: unknown): boolean {
  if (!isRecord(value) || value['source'] !== 'git') return true
  const optionalText = (field: unknown): boolean => field === undefined || typeof field === 'string'
  switch (value['type']) {
    case undefined:
    case 'committed':
      return typeof value['hash'] === 'string' && typeof value['message'] === 'string'
    case 'stashed':
      return typeof value['base'] === 'string' && optionalText(value['message'])
    default:
      return false
  }
}

/** A log as the coordinator takes it apart: its range, connection status, counts and entries. */
function isLog(value: unknown): boolean {
  if (!isRecord(value)) return false
  const { meta, summary } = value
  return (
    isRecord(meta) &&
    typeof meta['start'] === 'string' &&
    typeof meta['end'] === 'string' &&
    (meta['pending'] === undefined || isListOf(meta['pending'], isConnectionId)) &&
    (meta['incomplete'] === undefined || isIncompleteList(meta['incomplete'])) &&
    isRecord(summary) &&
    isListOf(summary['connections'], isConnectionCount) &&
    Array.isArray(value['entries']) &&
    value['entries'].every(isEntryRead)
  )
}

function isActivityState(value: unknown): value is ActivityState {
  if (!isRecord(value)) return false
  const kind = value['kind']
  if (typeof kind !== 'string' || !Object.hasOwn(ACTIVITY_KINDS, kind)) return false
  if (kind === 'running' || kind === 'ready') return isLog(value['log'])
  return kind === 'empty' || isCollectionFailure(value['failure'])
}

function isCollectionFailure(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value['start'] === 'string' &&
    typeof value['end'] === 'string' &&
    typeof value['error'] === 'string'
  )
}

/** Collect flattens the log or failure alongside the kind and stamp. */
export function isCollectAnswer(value: unknown): value is CollectAnswer {
  if (!isRecord(value) || !isRecord(value['stamp']) || !hasStamp(value['stamp'])) return false
  const kind = value['kind']
  if (kind === 'running' || kind === 'ready') return isLog(value)
  return kind === 'failed' && isCollectionFailure(value)
}

function isActivityUpdate(value: unknown): value is ActivityUpdate {
  return isRecord(value) && hasStamp(value) && isActivityState(value['state'])
}

function isProvidersUpdate(value: unknown): value is ProvidersUpdate {
  if (!isRecord(value) || !hasStamp(value)) return false
  const providers = value['providers']
  return (
    isRecord(providers) &&
    typeof providers['currentOs'] === 'string' &&
    isListOf(providers['providers'], isProviderInfo) &&
    isSecretStoreInfo(providers['secretStore'])
  )
}

// Every value of each union, typed by it, so a new one is a compile error until it is read.
const OS_STORE_STATES: Readonly<Record<OsStoreState, true>> = { ready: true, refused: true }
const KEY_FILE_REASONS: Readonly<Record<KeyFileReason, true>> = {
  noOsStore: true,
  forced: true,
  devProfile: true,
}
const NO_STORE_REASONS: Readonly<Record<NoStoreReason, true>> = { noOsStore: true }

export function isOneOf<T extends string>(
  value: unknown,
  values: Readonly<Record<T, true>>
): value is T {
  return typeof value === 'string' && Object.hasOwn(values, value)
}

/** Where new secrets are sealed, which the settings show: one of the store's own states. */
function isSecretStoreInfo(value: unknown): value is SecretStoreInfo {
  if (!isRecord(value)) return false
  switch (value['store']) {
    case 'os':
      return isOneOf(value['state'], OS_STORE_STATES)
    case 'file':
      return isOneOf(value['why'], KEY_FILE_REASONS)
    case 'unavailable':
      return isOneOf(value['why'], NO_STORE_REASONS)
    default:
      return false
  }
}

function isRuntimeState(value: unknown): value is RuntimeState {
  if (!isRecord(value)) return false
  const { activity, providers } = value
  return (
    isActivityUpdate(activity) &&
    isProvidersUpdate(providers) &&
    activity.epoch === providers.epoch &&
    activity.authority === providers.authority
  )
}
