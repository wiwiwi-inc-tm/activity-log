import { signal } from '@angular/core'
import type { ConnectionKey } from '../../../providers/connection'
import { type Failure, failureOf } from '../../../services/failure'

export type SourceOperation = 'save' | 'remove' | 'recheck'

/** One run of an operation: `id` names it, so only its own completion changes it. */
type Invocation =
  | { readonly id: number; readonly phase: 'running' }
  | { readonly id: number; readonly phase: 'failed'; readonly failure: Failure }

type OperationResult<T> =
  | { readonly kind: 'answered'; readonly value: T }
  | { readonly kind: 'failed'; readonly failure: Failure }
  | { readonly kind: 'superseded' }

/**
 * The saves, removals and checks a pane started, by connection and by kind: a save and a check
 * of one connection run side by side. The latest run of each owns its slot; an earlier one's
 * answer no longer changes it. A failure stays with its slot until that operation runs again.
 */
export class SourceOperations {
  private readonly invocations = signal<ReadonlyMap<string, Invocation>>(new Map())
  private lastId = 0

  isRunning(key: ConnectionKey, operation: SourceOperation): boolean {
    return this.invocations().get(slot(key, operation))?.phase === 'running'
  }

  failure(key: ConnectionKey, operation: SourceOperation): Failure | null {
    const invocation = this.invocations().get(slot(key, operation))
    return invocation?.phase === 'failed' ? invocation.failure : null
  }

  async run<T>(
    key: ConnectionKey,
    operation: SourceOperation,
    fallback: string,
    work: () => Promise<T>
  ): Promise<OperationResult<T>> {
    const id = ++this.lastId
    const name = slot(key, operation)
    this.set(name, { id, phase: 'running' })
    try {
      const value = await work()
      if (this.invocations().get(name)?.id !== id) return { kind: 'superseded' }
      this.set(name, null)
      return { kind: 'answered', value }
    } catch (error) {
      if (this.invocations().get(name)?.id !== id) return { kind: 'superseded' }
      const failure = failureOf(error, fallback)
      this.set(name, { id, phase: 'failed', failure })
      return { kind: 'failed', failure }
    }
  }

  private set(name: string, next: Invocation | null): void {
    this.invocations.update(invocations => {
      const updated = new Map(invocations)
      if (next === null) updated.delete(name)
      else updated.set(name, next)
      return updated
    })
  }
}

function slot(key: ConnectionKey, operation: SourceOperation): string {
  return `${operation}:${key}`
}
