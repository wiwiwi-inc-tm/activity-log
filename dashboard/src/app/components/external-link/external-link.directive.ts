import { Directive, ElementRef, inject, input } from '@angular/core'
import { ActivityBackendClient } from '../../services/backend/backend-client'
import { BackendFailure } from '../../services/backend/backend-failure'
import { failure, failureOf, failureWhile } from '../../services/failure'
import { ToastService } from '../../services/toast.service'

/**
 * A link that opens outside the app: a new browser tab, or the default browser on desktop,
 * where the web view cannot open one itself. Only http(s) links are opened. A link that does not
 * open says so, as a copy that fails does.
 */
@Directive({
  selector: 'a[appExternalLink], button[appExternalLink]',
  host: {
    '[attr.href]': 'isAnchor ? appExternalLink() : null',
    '[attr.target]': "isAnchor ? '_blank' : null",
    '[attr.rel]': "isAnchor ? 'noopener noreferrer' : null",
    '(click)': 'open($event)',
    '(auxclick)': 'open($event)',
  },
})
export class ExternalLinkDirective {
  readonly appExternalLink = input.required<string>()
  protected readonly isAnchor =
    inject<ElementRef<HTMLElement>>(ElementRef).nativeElement instanceof HTMLAnchorElement
  private readonly backend = inject(ActivityBackendClient)
  private readonly toast = inject(ToastService)

  protected open(event: Event): void {
    // A right click opens the context menu; the middle button opens like a click.
    if (event.type === 'auxclick') {
      if (!this.isAnchor || !(event instanceof MouseEvent) || event.button !== 1) return
    }
    event.preventDefault()
    this.backend.openUrl(this.appExternalLink()).catch((error: unknown) => {
      if (this.isAnchor) {
        this.toast.failure(failureWhile('Opening the link', error))
        return
      }
      // The toast logs its cause. Keep the error kind without echoing a private image URL.
      const message = 'Could not open the link in your browser.'
      this.toast.failure(
        error instanceof BackendFailure
          ? failureOf(new BackendFailure(error.kind, message))
          : failure(message)
      )
    })
  }
}
