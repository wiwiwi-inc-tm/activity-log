import { Service, inject, type ResourceRef } from '@angular/core'
import type {
  CollectAnswer,
  CollectRequest,
  AddConnectionRequestDto,
  AddConnectionResponseDto,
  ConnectionId,
  ExportOutcome,
  ExportRequest,
  LegacyImportReportDto,
  OpenLocalFixRequest,
  ProviderConfigCheckResponseDto,
  ProviderConfigSaveRequestDto,
  ProviderConfigSaveResponseDto,
  ProviderConfigSnapshotDto,
  RemoveConnectionRequestDto,
  RecheckAnswer,
  RelatedRequest,
  RelatedResponse,
  UpdateInfo,
} from '../../generated/activity'
import { BackendOperations, type ReadOperation } from './backend-contract'
import { BackendFailure } from './backend-failure'
import { BackendTransport, type UpdateStreamHandlers } from './backend-transport'
import type { RuntimeStream } from './runtime-stream'

/** Every backend operation, defined once over whichever transport the runtime picked. */
@Service()
export class ActivityBackendClient {
  private readonly transport = inject(BackendTransport)

  /** A read from `BackendOperations` as a signal resource. */
  readResource<Res>(read: ReadOperation<Res>): ResourceRef<Res | undefined> {
    return this.transport.resource(read)
  }

  collect(request: CollectRequest): Promise<CollectAnswer> {
    return this.transport.call(BackendOperations.collect, request)
  }

  smartSuggestionsEnabled(): Promise<boolean> {
    return this.transport.call(BackendOperations.smartSuggestionsEnabled, undefined)
  }

  setSmartSuggestions(enabled: boolean): Promise<boolean> {
    return this.transport.call(BackendOperations.setSmartSuggestions, enabled)
  }

  async findRelated(request: RelatedRequest): Promise<RelatedResponse> {
    const count = request.titles.length
    const answer = await this.transport.call(BackendOperations.findRelated, request)
    if ('indices' in answer && answer.indices.some(index => index >= count)) {
      throw new BackendFailure('internal', 'The desktop app returned an unknown title index')
    }
    return answer
  }

  getProviderConfig(): Promise<ProviderConfigSnapshotDto> {
    return this.transport.call(BackendOperations.providerConfig, undefined)
  }

  saveProviderConfig(
    request: ProviderConfigSaveRequestDto
  ): Promise<ProviderConfigSaveResponseDto> {
    return this.transport.call(BackendOperations.saveProviderConfig, request)
  }

  checkProviderConfig(
    request: ProviderConfigSaveRequestDto
  ): Promise<ProviderConfigCheckResponseDto> {
    return this.transport.call(BackendOperations.checkProviderConfig, request)
  }

  addConnection(request: AddConnectionRequestDto): Promise<AddConnectionResponseDto> {
    return this.transport.call(BackendOperations.addConnection, request)
  }

  recheckConnection(connection: ConnectionId): Promise<RecheckAnswer> {
    return this.transport.call(BackendOperations.recheckConnection, connection)
  }

  removeConnection(request: RemoveConnectionRequestDto): Promise<ProviderConfigSaveResponseDto> {
    return this.transport.call(BackendOperations.removeConnection, request)
  }

  export(request: ExportRequest): Promise<ExportOutcome> {
    return this.transport.saveExport(request)
  }

  /** What the desktop app's import of 0.0.7's settings did at this start, once; desktop only. */
  takeLegacyImportReport(): Promise<LegacyImportReportDto | null> {
    return this.transport.call(BackendOperations.takeLegacyImportReport, undefined)
  }

  /** Imports 0.0.7's settings now, where that is still due, the keychain allowed to ask. */
  importLegacySettings(): Promise<LegacyImportReportDto | null> {
    return this.transport.call(BackendOperations.importLegacySettings, undefined)
  }

  /** Opens an http(s) link outside the app, in whichever shell the dashboard runs. */
  openUrl(url: string): Promise<void> {
    return this.transport.openUrl(url)
  }

  async openLocalFix(request: OpenLocalFixRequest): Promise<void> {
    await this.transport.call(BackendOperations.openLocalFix, request)
  }

  openUpdateStream(handlers: UpdateStreamHandlers): RuntimeStream | null {
    return this.transport.openUpdateStream(handlers)
  }

  getUpdateState(): Promise<UpdateInfo> {
    return this.transport.call(BackendOperations.getUpdateState, undefined)
  }

  /** Starts a check for an update; desktop only, as are the two below. */
  checkForUpdate(): Promise<UpdateInfo> {
    return this.transport.call(BackendOperations.checkForUpdate, undefined)
  }

  /** Starts downloading `version`, the one on offer. */
  downloadUpdate(version: string): Promise<UpdateInfo> {
    return this.transport.call(BackendOperations.downloadUpdate, { version })
  }

  /** Installs `version`, the one downloaded, which the user confirmed; the app then restarts. */
  installUpdate(version: string): Promise<UpdateInfo> {
    return this.transport.call(BackendOperations.installUpdate, { version })
  }

  /** Awaited so it resolves `undefined`: an empty response arrives as `null` on both transports. */
  async clearLogs(): Promise<void> {
    await this.transport.call(BackendOperations.clearLogs, undefined)
  }
}
