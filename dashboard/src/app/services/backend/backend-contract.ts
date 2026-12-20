import {
  DESKTOP_COMMANDS,
  FIND_LIMIT,
  type AddConnectionRequestDto,
  type AddConnectionResponseDto,
  type CollectAnswer,
  type CollectRequest,
  type ConnectionId,
  type ExportFile,
  type ExportOutcome,
  type ExportRequest,
  type LegacyImportReportDto,
  type LogsResponse,
  type OpenLocalFixRequest,
  type ProviderConfigCheckResponseDto,
  type ProviderConfigSaveRequestDto,
  type ProviderConfigSaveResponseDto,
  type ProviderConfigSnapshotDto,
  type RemoveConnectionRequestDto,
  type RecheckAnswer,
  type RelatedRequest,
  type RelatedResponse,
  type RuntimeState,
  type UpdateInfo,
  type UpdateRequest,
} from '../../generated/activity'
import { BackendFailure } from './backend-failure'
import { hasSavedSettings, isSettingsCheck, isSettingsSnapshot } from './provider-config-response'
import { isCollectAnswer, isRecord } from './runtime-message'
import { isUpdateInfo } from './update-info'

/** A command the desktop app registers (`core::ipc`). */
export type DesktopCommand = (typeof DESKTOP_COMMANDS)[keyof typeof DESKTOP_COMMANDS]

export type HttpMethod = 'GET' | 'POST' | 'DELETE'

export interface HttpEndpoint<Method extends HttpMethod = HttpMethod> {
  readonly method: Method
  readonly url: string
}

/**
 * One backend operation, declared once. `request` and `response` exist only in the type system:
 * they let a transport call be typed from the operation alone.
 */
export interface BackendOperation<Req, Res> {
  /** Names the operation in errors. */
  readonly label: string
  /** Tauri command; its payload is passed as `{ request }`. `null` marks a browser-only operation. */
  readonly tauriCommand: DesktopCommand | null
  /** `null` marks a desktop-only operation. */
  readonly http: HttpEndpoint | null
  readonly request?: Req
  readonly response?: Res
  readonly validate?: (response: unknown) => boolean
}

export function checkedResponse<Req, Res>(
  operation: BackendOperation<Req, Res>,
  response: Res,
  sender: 'backend' | 'desktop app'
): Res {
  if (operation.validate && !operation.validate(response)) {
    throw new BackendFailure(
      'internal',
      `The ${sender} sent an unreadable response for ${operation.label}`
    )
  }
  return response
}

/** An operation without a request, served by `GET`; usable as a signal resource. */
export interface ReadOperation<Res> extends BackendOperation<void, Res> {
  readonly http: HttpEndpoint<'GET'> | null
}

interface OperationSpec {
  readonly label: string
  readonly tauri: DesktopCommand | null
  readonly validate?: (response: unknown) => boolean
}

function read<Res>(spec: OperationSpec & { readonly route?: string }): ReadOperation<Res> {
  return {
    label: spec.label,
    tauriCommand: spec.tauri,
    ...(spec.validate && { validate: spec.validate }),
    http: spec.route ? { method: 'GET', url: spec.route } : null,
  }
}

function command<Req, Res>(
  spec: OperationSpec & { readonly http?: HttpEndpoint }
): BackendOperation<Req, Res> {
  return {
    label: spec.label,
    tauriCommand: spec.tauri,
    http: spec.http ?? null,
    ...(spec.validate && { validate: spec.validate }),
  }
}

export const BackendOperations = {
  smartSuggestionsEnabled: read<boolean>({
    label: 'Smart suggestions',
    tauri: DESKTOP_COMMANDS.smartSuggestionsEnabled,
    validate: value => typeof value === 'boolean',
  }),
  setSmartSuggestions: command<boolean, boolean>({
    label: 'Change smart suggestions',
    tauri: DESKTOP_COMMANDS.setSmartSuggestions,
    validate: value => typeof value === 'boolean',
  }),
  findRelated: command<RelatedRequest, RelatedResponse>({
    label: 'Related activity',
    tauri: DESKTOP_COMMANDS.findRelated,
    validate: (value): boolean => {
      if (!isRecord(value) || Object.keys(value).length !== 1) return false
      if ('intent' in value) {
        const intent = value['intent']
        return intent === 'overview' || intent === 'person' || intent === 'greeting'
      }
      const indices = value['indices']
      return (
        Array.isArray(indices) &&
        indices.length <= FIND_LIMIT &&
        indices.every(index => Number.isSafeInteger(index) && index >= 0) &&
        new Set(indices).size === indices.length
      )
    },
  }),
  /**
   * Both parts of the host's state, as one coherent pair with the host's stamps: the desktop
   * app's handshake before its events. The browser follows `GET /api/events` instead.
   */
  runtimeState: read<RuntimeState>({
    label: 'Runtime state',
    tauri: DESKTOP_COMMANDS.getRuntimeState,
  }),
  providerConfig: read<ProviderConfigSnapshotDto>({
    label: 'Provider configuration',
    tauri: DESKTOP_COMMANDS.getProviderConfig,
    validate: isSettingsSnapshot,
  }),
  logs: read<LogsResponse>({ label: 'Logs', tauri: DESKTOP_COMMANDS.getLogs, route: '/api/logs' }),
  collect: command<CollectRequest, CollectAnswer>({
    label: 'Collect',
    tauri: DESKTOP_COMMANDS.collect,
    validate: isCollectAnswer,
    http: { method: 'POST', url: '/api/collect' },
  }),
  saveProviderConfig: command<ProviderConfigSaveRequestDto, ProviderConfigSaveResponseDto>({
    label: 'Provider configuration',
    tauri: DESKTOP_COMMANDS.saveProviderConfig,
    validate: hasSavedSettings,
  }),
  /** The issues a save would be refused for, at their fields; nothing is saved. */
  checkProviderConfig: command<ProviderConfigSaveRequestDto, ProviderConfigCheckResponseDto>({
    label: 'Check settings',
    tauri: DESKTOP_COMMANDS.checkProviderConfig,
    validate: isSettingsCheck,
  }),
  addConnection: command<AddConnectionRequestDto, AddConnectionResponseDto>({
    label: 'Add source',
    tauri: DESKTOP_COMMANDS.addConnection,
    validate: hasSavedSettings,
  }),
  /** Runs a source's startup check again; the backend then collects its kind again. */
  recheckConnection: command<ConnectionId, RecheckAnswer>({
    label: 'Check again',
    tauri: DESKTOP_COMMANDS.recheckConnection,
    http: { method: 'POST', url: '/api/connections/recheck' },
  }),
  removeConnection: command<RemoveConnectionRequestDto, ProviderConfigSaveResponseDto>({
    label: 'Remove source',
    tauri: DESKTOP_COMMANDS.removeConnection,
    validate: hasSavedSettings,
  }),
  /** Renders the export and saves it through a native dialog. */
  saveExport: command<ExportRequest, ExportOutcome>({
    label: 'Export',
    tauri: DESKTOP_COMMANDS.saveExport,
  }),
  /** Renders the export for the browser to download. */
  renderExport: command<ExportRequest, ExportFile>({
    label: 'Export',
    tauri: null,
    http: { method: 'POST', url: '/api/export' },
  }),
  /** The `activity-log:` link that launched the desktop app, once; later ones come as events. */
  takeLaunchDeepLink: command<void, string | null>({
    label: 'Deep link',
    tauri: DESKTOP_COMMANDS.takeLaunchDeepLink,
  }),
  /** What the desktop app's one import of 0.0.7's settings did at this start, once. */
  takeLegacyImportReport: command<void, LegacyImportReportDto | null>({
    label: 'Importing 0.0.7 settings',
    tauri: DESKTOP_COMMANDS.takeLegacyImportReport,
  }),
  /** The import of 0.0.7's settings again, the keychain allowed to ask; the user chose it. */
  importLegacySettings: command<void, LegacyImportReportDto | null>({
    label: 'Importing 0.0.7 settings',
    tauri: DESKTOP_COMMANDS.importLegacySettings,
  }),
  /** Opens a web link in the default browser; the browser opens links itself. */
  openUrl: command<string, void>({ label: 'Open link', tauri: DESKTOP_COMMANDS.openUrl }),
  openLocalFix: command<OpenLocalFixRequest, void>({
    label: 'Open recovery target',
    tauri: DESKTOP_COMMANDS.openLocalFix,
  }),
  /** The desktop app's updates now; it sends each change as the `update` event. */
  getUpdateState: read<UpdateInfo>({
    label: 'Updates',
    tauri: DESKTOP_COMMANDS.getUpdateState,
    validate: isUpdateInfo,
  }),
  /** Starts a check for an update; answers the state it installed, and events follow. */
  checkForUpdate: command<void, UpdateInfo>({
    label: 'Check for updates',
    tauri: DESKTOP_COMMANDS.checkForUpdate,
    validate: isUpdateInfo,
  }),
  /** Starts downloading the offered version; progress and the result follow as events. */
  downloadUpdate: command<UpdateRequest, UpdateInfo>({
    label: 'Download the update',
    tauri: DESKTOP_COMMANDS.downloadUpdate,
    validate: isUpdateInfo,
  }),
  /** Installs the downloaded version the user confirmed in the app, then restarts it. */
  installUpdate: command<UpdateRequest, UpdateInfo>({
    label: 'Install the update',
    tauri: DESKTOP_COMMANDS.installUpdate,
    validate: isUpdateInfo,
  }),
  clearLogs: command<void, void>({
    label: 'Clear logs',
    tauri: DESKTOP_COMMANDS.clearLogs,
    http: { method: 'DELETE', url: '/api/logs' },
  }),
} as const
