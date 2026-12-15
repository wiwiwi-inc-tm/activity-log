import {
  Component,
  ElementRef,
  afterRenderEffect,
  inject,
  input,
  linkedSignal,
  signal,
  viewChild,
} from '@angular/core'
import { MatIconModule } from '@angular/material/icon'
import { resizeObserver } from '@signality/core/observers/resize-observer'
import type { DescriptionBlock } from '../../generated/activity'
import { RuntimeEnvironmentService } from '../../services/backend/runtime-environment.service'
import { isWebLink } from '../../utils/text-links'
import { ExternalLinkDirective } from '../external-link/external-link.directive'
import { DescriptionRunsComponent } from './description-runs.component'

let nextId = 0

/**
 * A meeting description in the paragraphs, headings, lists and images the backend read it in,
 * its links clickable, cut to a few lines with a toggle when it is longer. The text is never
 * read as markup. An image that does not load, or whose data the feed lacks, shows as its alt
 * text. Desktop offers to open images externally. Decorative images stay silent.
 */
@Component({
  selector: 'app-meeting-description',
  imports: [DescriptionRunsComponent, ExternalLinkDirective, MatIconModule],
  templateUrl: './meeting-description.component.html',
  styleUrl: './meeting-description.component.scss',
})
export class MeetingDescriptionComponent {
  /** The description as the backend laid it out. */
  readonly blocks = input.required<readonly DescriptionBlock[]>()

  protected readonly id = `meeting-description-${nextId++}`
  protected readonly isDesktop = inject(RuntimeEnvironmentService).isTauri()
  /** Collapsed again whenever another description is shown. */
  protected readonly expanded = linkedSignal({ source: this.blocks, computation: () => false })
  /** Whether the clamped text hides lines, measured after rendering. */
  protected readonly overflowing = signal(false)
  /** The indexes of the image blocks that failed to load. */
  protected readonly failedImages = linkedSignal({
    source: this.blocks,
    computation: (): ReadonlySet<number> => new Set(),
  })
  private readonly body = viewChild.required<ElementRef<HTMLElement>>('body')

  constructor() {
    afterRenderEffect({
      read: () => {
        this.blocks()
        this.failedImages()
        this.measure()
      },
    })
    // A wider or narrower column scales the images and rewraps the text.
    resizeObserver(this.body, () => this.measure())
  }

  /**
   * The clamp's height, read while the clamped text overflows it: then the box is exactly the
   * clamp. An open description is measured against it, without clamping it again to look.
   */
  private clampHeight: number | null = null

  /**
   * Measures again: after rendering, when an image is in and when the column changes size, both
   * of which change the height of the text.
   */
  protected measure(): void {
    const element = this.body().nativeElement
    if (!this.expanded()) {
      const overflowing = element.scrollHeight > element.clientHeight + 1
      if (overflowing) this.clampHeight = element.clientHeight
      this.overflowing.set(overflowing)
    } else if (this.clampHeight !== null) {
      this.overflowing.set(element.scrollHeight > this.clampHeight + 1)
    }
  }

  /** Cached descriptions can predate the collector's image checks. */
  protected imageSource(src: string | undefined): string | null {
    if (typeof src !== 'string' || !/^https:\/\//i.test(src) || !isWebLink(src)) return null
    const url = new URL(src)
    return url.username === '' && url.password === '' ? url.href : null
  }

  protected imageFailed(index: number): void {
    this.failedImages.update(failed => new Set(failed).add(index))
  }

  protected toggle(): void {
    this.expanded.update(expanded => !expanded)
  }
}
