import { resource, type ResourceRef, Service } from '@angular/core'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { BackendOperations, type BackendOperation, type ReadOperation } from './backend-contract'
import { BackendFailure, tauriFailureOf, unsupportedIn } from './backend-failure'
import type { BackendTransport } from './backend-transport'
import { decodeRuntimeMessage } from './runtime-message'
import { isUpdateInfo } from './update-info'
import {
  deliver,
  epochOf,
  type RuntimeEventName,
  type RuntimeMessage,
  type RuntimeStream,
  type RuntimeStreamHandlers,
} from './runtime-stream'
import {
  DESKTOP_EVENTS,
  type ExportOutcome,
  type ExportRequest,
  type UpdateInfo,
} from '../../generated/activity'

@Service()
export class TauriBackendTransport implements BackendTransport {
  resource<Res>(read: ReadOperation<Res>): ResourceRef<Res | undefined> {
    return resource({ loader: ({ abortSignal }) => this.call(read, undefined, abortSignal) })
  }

  /** Rejects with a `BackendFailure`, or with the signal's reason once the caller aborts. */
  call<Req, Res>(
    operation: BackendOperation<Req, Res>,
    request: NoInfer<Req>,
    signal?: AbortSignal
  ): Promise<Res> {
    const command = operation.tauriCommand
    if (signal?.aborted) return Promise.reject(signal.reason)
    if (command === null) return Promise.reject(unsupportedIn('the browser', operation.label))
    const args = request === undefined ? undefined : { request }
    const answer = invoke<Res>(command, args)
      .catch((error: unknown) => {
        throw tauriFailureOf(error)
      })
      .then(response => {
        if (operation.validate && !operation.validate(response)) {
          throw new BackendFailure(
            'internal',
            `The desktop app sent an unreadable response for ${operation.label}`
          )
        }
        return response
      })
    // An invoke cannot be cancelled: an abort only stops the caller waiting for it.
    return signal === undefined ? answer : Promise.race([answer, abortOf(signal)])
  }

  saveExport(request: ExportRequest): Promise<ExportOutcome> {
    return this.call(BackendOperations.saveExport, request)
  }

  async openUrl(url: string): Promise<void> {
    await this.call(BackendOperations.openUrl, url)
  }

  /**
   * Listens to the `state`, `activity` and `providers` events first, then reads the pair
   * (`get_runtime_state`) and delivers it as the stream's first `state`. Until then only the
   * latest message of each event is kept; once the pair is in they follow it, and then each
   * event as it comes, as long as it is of the pair's host (one queued before a restart is
   * dropped). Every payload, the pair's too, is checked (`decodeRuntimeMessage`); one that does
   * not fit, a listener or the read failing ends the stream. Every listener is removed when it
   * ends, also one that is registered only after, and what it kept is let go.
   */
  openRuntimeStream(handlers: RuntimeStreamHandlers): RuntimeStream {
    let open = true
    const unlisteners: UnlistenFn[] = []
    /** The host of the pair the stream started with; until it is known, `early` keeps messages. */
    let epoch: string | null = null
    const early = new Map<RuntimeEventName, RuntimeMessage>()
    const close = (): void => {
      open = false
      early.clear()
      for (const unlisten of unlisteners.splice(0)) unlisten()
    }
    const lose = (failure: BackendFailure): void => {
      if (!open) return
      close()
      handlers.lost(failure)
    }
    const unreadable = (name: RuntimeEventName): BackendFailure =>
      new BackendFailure('internal', `The desktop app sent a ${name} this dashboard cannot read`)
    const forward = (message: RuntimeMessage): void => {
      if (open && epochOf(message) === epoch) deliver(handlers, message)
    }
    const receive = (name: RuntimeEventName, payload: unknown): void => {
      if (!open) return
      const message = decodeRuntimeMessage(name, payload)
      if (message === null) return lose(unreadable(name))
      if (epoch === null) early.set(name, message)
      else forward(message)
    }
    const register = async (name: RuntimeEventName): Promise<void> => {
      const unlisten = await listen<unknown>(name, event => receive(name, event.payload))
      if (open) unlisteners.push(unlisten)
      else unlisten()
    }
    const start = async (): Promise<void> => {
      await Promise.all([register('state'), register('activity'), register('providers')]).catch(
        (error: unknown) => {
          throw tauriFailureOf(error)
        }
      )
      if (!open) return
      const read: unknown = await this.call(BackendOperations.runtimeState, undefined)
      if (!open) return
      const pair = decodeRuntimeMessage('state', read)
      if (pair?.event !== 'state') return lose(unreadable('state'))
      epoch = pair.payload.activity.epoch
      handlers.state(pair.payload)
      const kept = (['state', 'activity', 'providers'] as const).flatMap(name => {
        const message = early.get(name)
        return message === undefined ? [] : [message]
      })
      early.clear()
      for (const message of kept) forward(message)
    }
    start().catch((error: unknown) =>
      lose(
        error instanceof BackendFailure
          ? error
          : new BackendFailure('internal', 'Following the desktop app failed', { cause: error })
      )
    )
    return { close }
  }

  /**
   * Listens first, so no link falls between the launch link and the first event, and holds the
   * links that arrive until the launch link is in: it is older, so it opens first. The held
   * links open in order after it, whatever `take_launch_deep_link` answered. The desktop keeps
   * only the latest link while no page asks (`desktop/src/deep_link`), and the last navigation
   * wins either way. The runtime stream's early buffer is not shared: it keeps each event's
   * latest message for the epoch of its handshake pair, and links have no epoch; their order
   * against the launch link is what matters here.
   */
  async listenForDeepLinks(open: (link: string) => void): Promise<void> {
    let held: string[] | null = []
    await listen<string>(DESKTOP_EVENTS.deepLink, event => {
      if (held === null) open(event.payload)
      else held.push(event.payload)
    }).catch((error: unknown) => {
      throw tauriFailureOf(error)
    })
    const release = (): void => {
      const links = held ?? []
      held = null
      for (const link of links) open(link)
    }
    const launch = await this.call(BackendOperations.takeLaunchDeepLink, undefined).catch(
      (error: unknown) => {
        release()
        throw error
      }
    )
    if (launch !== null) open(launch)
    release()
  }

  /**
   * Listens to the `update` event first and keeps the highest revision it brings, then reads the
   * state (`get_update_state`) and hands over the higher of the two; after that each event as it
   * comes. Nothing falls between the read and the first event. A payload that does not fit is
   * logged and dropped; the read is checked by its operation. When the read fails, the kept event
   * is handed over and events follow all the same.
   */
  async followUpdates(sink: (info: UpdateInfo) => void): Promise<void> {
    let kept: UpdateInfo | null = null
    let reading = true
    const higher = (a: UpdateInfo | null, b: UpdateInfo): UpdateInfo =>
      a !== null && a.revision > b.revision ? a : b
    await listen<unknown>(DESKTOP_EVENTS.update, event => {
      const info = event.payload
      if (!isUpdateInfo(info)) {
        console.warn('The desktop app sent an update state this dashboard cannot read', info)
      } else if (reading) {
        kept = higher(kept, info)
      } else {
        sink(info)
      }
    }).catch((error: unknown) => {
      throw tauriFailureOf(error)
    })
    const handOver = (read: UpdateInfo | null): void => {
      reading = false
      const first = read === null ? kept : higher(kept, read)
      kept = null
      if (first !== null) sink(first)
    }
    const read = await this.call(BackendOperations.getUpdateState, undefined).catch(
      (error: unknown) => {
        handOver(null)
        throw error
      }
    )
    handOver(read)
  }
}

/**
 * Rejects once `signal` is aborted, with its reason. A plain listener: it is per call, outside
 * any injection context a Signality `listener` needs, and `once` removes it.
 */
function abortOf(signal: AbortSignal): Promise<never> {
  return new Promise((_, reject) => {
    if (signal.aborted) reject(signal.reason)
    else signal.addEventListener('abort', () => reject(signal.reason), { once: true })
  })
}
