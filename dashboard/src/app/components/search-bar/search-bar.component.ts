import { Component, type ElementRef, input, model, output, viewChild } from '@angular/core'
import { form, FormField } from '@angular/forms/signals'
import { MatIconModule } from '@angular/material/icon'
import type { ShortcutId } from '../../models/shortcuts'
import { IconButtonComponent } from '../button/icon-button.component'
import { ButtonComponent } from '../button/button.component'
import { KeyTagComponent } from '../shortcut/key-tag.component'
import { ShortcutDirective } from '../shortcut/shortcut.directive'

@Component({
  selector: 'app-search-bar',
  imports: [
    FormField,
    ButtonComponent,
    IconButtonComponent,
    KeyTagComponent,
    MatIconModule,
    ShortcutDirective,
  ],
  templateUrl: './search-bar.component.html',
  styleUrl: './search-bar.component.scss',
})
export class SearchBarComponent {
  readonly placeholder = input('Search…')
  /** The accessible name; the placeholder when unset. */
  readonly label = input<string>()
  readonly clearLabel = input('Clear search')
  /** The shortcut that focuses the field, of the view it is in; its key tag shows while empty. */
  readonly shortcut = input<ShortcutId | null>(null)
  readonly value = model('')
  /** null for a plain filter without ranked results. */
  readonly findActive = input<boolean | null>(null)
  readonly submitFind = output<void>()
  private readonly field = viewChild.required<ElementRef<HTMLInputElement>>('input')
  protected readonly query = form(this.value)

  focus(): void {
    this.field().nativeElement.focus({ preventScroll: true })
  }

  protected key(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) return
    if (event.key === 'Escape' && !this.findActive()) {
      event.preventDefault()
      if (!event.repeat) this.clear()
    }
    if (event.key === 'Enter' && this.findActive() !== null && !event.repeat) {
      event.preventDefault()
      this.submitFind.emit()
    }
  }

  protected clear(): void {
    this.value.set('')
  }
}
