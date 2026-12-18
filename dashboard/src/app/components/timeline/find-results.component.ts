import { DatePipe } from '@angular/common'
import { Component, computed, inject, output } from '@angular/core'
import { MatTooltipModule } from '@angular/material/tooltip'
import type { DirectHit } from '../../models/find-activity'
import { getProviderAdapter } from '../../providers/provider-adapter'
import { ButtonComponent } from '../button/button.component'
import { IconButtonComponent } from '../button/icon-button.component'
import { SourceBadgeComponent } from '../source-badge/source-badge.component'
import { TimelineFind } from './timeline-find.service'

@Component({
  selector: 'app-find-results',
  imports: [DatePipe, ButtonComponent, IconButtonComponent, SourceBadgeComponent, MatTooltipModule],
  templateUrl: './find-results.component.html',
  styleUrl: './find-results.component.scss',
})
export class FindResultsComponent {
  readonly dismiss = output<void>()
  protected readonly find = inject(TimelineFind)
  protected readonly provider = getProviderAdapter
  protected readonly rows = computed<readonly DirectHit[]>(() => {
    const result = this.find.results()
    if (!result) return []
    return result.kind === 'done' ? [...result.direct, ...result.related] : result.direct
  })
}
