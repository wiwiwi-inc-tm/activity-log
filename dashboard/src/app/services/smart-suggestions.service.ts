import { Service, computed, inject, signal } from '@angular/core'
import { ActivityBackendClient } from './backend/backend-client'
import { RuntimeEnvironmentService } from './backend/runtime-environment.service'
import { failureWhile, type Failure } from './failure'

/** Installation is the opt-in. Neither navigation nor a search can start a download. */
@Service()
export class SmartSuggestions {
  private readonly client = inject(ActivityBackendClient)
  private readonly runtime = inject(RuntimeEnvironmentService)
  private readonly installed = signal(false)
  private readonly operation = signal<'checking' | 'downloading' | 'removing' | null>(null)
  readonly busy = this.operation.asReadonly()
  readonly enabled = computed(() => this.installed() && !this.busy())
  readonly error = signal<Failure | null>(null)

  constructor() {
    if (this.runtime.isTauri()) void this.check()
  }

  private async check(): Promise<void> {
    this.operation.set('checking')
    try {
      this.installed.set(await this.client.smartSuggestionsEnabled())
    } catch (error) {
      this.error.set(failureWhile('Checking smart suggestions', error))
    } finally {
      this.operation.set(null)
    }
  }

  async change(enable: boolean): Promise<void> {
    if (!this.runtime.isTauri() || this.busy() || this.installed() === enable) return
    this.operation.set(enable ? 'downloading' : 'removing')
    this.error.set(null)
    try {
      this.installed.set(await this.client.setSmartSuggestions(enable))
    } catch (error) {
      this.error.set(failureWhile(enable ? 'Model download' : 'Model removal', error))
    } finally {
      this.operation.set(null)
    }
  }
}
