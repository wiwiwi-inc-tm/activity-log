import { Component, inject } from '@angular/core'
import { MAT_DIALOG_DATA, MatDialog, MatDialogModule } from '@angular/material/dialog'
import { firstValueFrom } from 'rxjs'
import type { UpdateOffer } from '../../../generated/activity'
import { ButtonComponent } from '../../button/button.component'
import { ExternalLinkDirective } from '../../external-link/external-link.directive'

/**
 * Shows the version on offer and its notes before anything is downloaded; resolves to whether
 * the user chose Download. The notes come unsigned with the release, so they are plain text:
 * nothing in them becomes markup, a link or an image.
 */
export async function openReleaseNotes(dialog: MatDialog, offer: UpdateOffer): Promise<boolean> {
  const ref = dialog.open<ReleaseNotesDialogComponent, UpdateOffer, boolean>(
    ReleaseNotesDialogComponent,
    {
      data: offer,
      panelClass: 'app-dialog-panel',
      backdropClass: 'settings-dialog-backdrop',
      width: 'min(520px, var(--dialog-max-width))',
      maxHeight: 'var(--dialog-max-height)',
      autoFocus: 'first-tabbable',
      restoreFocus: true,
    }
  )
  return (await firstValueFrom(ref.afterClosed())) === true
}

@Component({
  selector: 'app-release-notes-dialog',
  imports: [ButtonComponent, ExternalLinkDirective, MatDialogModule],
  templateUrl: './release-notes-dialog.component.html',
  styleUrl: './release-notes-dialog.component.scss',
})
export class ReleaseNotesDialogComponent {
  protected readonly offer = inject<UpdateOffer>(MAT_DIALOG_DATA)
}
