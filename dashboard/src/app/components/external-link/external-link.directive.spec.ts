import { Component } from '@angular/core'
import { render, screen } from '@testing-library/angular'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { ActivityBackendClient } from '../../services/backend/backend-client'
import { BackendFailure } from '../../services/backend/backend-failure'
import type { Failure } from '../../services/failure'
import { ToastService } from '../../services/toast.service'
import { ExternalLinkDirective } from './external-link.directive'

@Component({
  imports: [ExternalLinkDirective],
  template: `<a appExternalLink="https://example.org/issue/1">The issue</a>
    <button type="button" appExternalLink="https://example.org/photo.jpg">Photo</button>`,
})
class LinkHost {}

async function setup(openUrl: (url: string) => Promise<void>): Promise<{
  failure: ReturnType<typeof vi.fn<(failure: Failure) => void>>
}> {
  const failure = vi.fn<(failure: Failure) => void>()
  await render(LinkHost, {
    providers: [
      { provide: ActivityBackendClient, useValue: { openUrl } },
      { provide: ToastService, useValue: { failure } },
    ],
  })
  return { failure }
}

describe('ExternalLinkDirective', () => {
  it('opens the link through the backend', async () => {
    const openUrl = vi.fn((): Promise<void> => Promise.resolve())
    const { failure } = await setup(openUrl)

    const link = screen.getByRole('link', { name: 'The issue' })
    expect(link.getAttribute('href')).toBe('https://example.org/issue/1')
    expect(link.getAttribute('target')).toBe('_blank')
    expect(link.getAttribute('rel')).toBe('noopener noreferrer')
    await userEvent.click(link)

    expect(openUrl).toHaveBeenCalledWith('https://example.org/issue/1')
    await Promise.resolve()
    expect(failure).not.toHaveBeenCalled()
  })

  it('keeps Angular URL sanitization on an anchor', async () => {
    const warning = vi.spyOn(console, 'warn').mockImplementation(() => {})
    try {
      await render('<a appExternalLink="javascript:void(0)">Unsafe</a>', {
        imports: [ExternalLinkDirective],
        providers: [{ provide: ActivityBackendClient, useValue: { openUrl: vi.fn() } }],
      })
      expect(screen.getByText('Unsafe').getAttribute('href')).toBe('unsafe:javascript:void(0)')
    } finally {
      warning.mockRestore()
    }
  })

  it('only handles middle clicks on anchors', async () => {
    const openUrl = vi.fn((): Promise<void> => Promise.resolve())
    await setup(openUrl)
    const link = screen.getByRole('link')
    const button = screen.getByRole('button')
    const auxClick = (element: HTMLElement, button: number): boolean =>
      element.dispatchEvent(new MouseEvent('auxclick', { button, cancelable: true }))
    expect(auxClick(link, 2)).toBe(true)
    expect(auxClick(button, 1)).toBe(true)
    expect(openUrl).not.toHaveBeenCalled()
    expect(auxClick(link, 1)).toBe(false)
    expect(openUrl).toHaveBeenCalledWith('https://example.org/issue/1')
  })

  it('reports a failed button action without exposing the URL in the toast or log', async () => {
    const { failure } = await setup(url => Promise.reject(new BackendFailure('unsupported', url)))
    await userEvent.click(screen.getByRole('button'))

    await vi.waitFor(() => expect(failure).toHaveBeenCalledTimes(1))
    const [notice] = failure.mock.calls[0]
    expect(notice.message).not.toContain('example.org')
    expect(notice).toMatchObject({ kind: 'backend', cause: { kind: 'unsupported' } })
    expect(String(notice.cause)).not.toContain('example.org')
  })

  it('says so when the link does not open, the error kept as its cause', async () => {
    const refused = new BackendFailure('unsupported', 'no browser to open it in')
    const { failure } = await setup(() => Promise.reject(refused))

    await userEvent.click(screen.getByRole('link', { name: 'The issue' }))

    await vi.waitFor(() => expect(failure).toHaveBeenCalledTimes(1))
    expect(failure.mock.calls[0][0]).toMatchObject({ kind: 'backend', cause: refused })
  })
})
