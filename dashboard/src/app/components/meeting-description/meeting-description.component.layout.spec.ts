import { render, screen } from '@testing-library/angular'
import { expect, it } from 'vitest'
import { userEvent } from 'vitest/browser'
import { RuntimeEnvironmentService } from '../../services/backend/runtime-environment.service'
import { MockBackendTransport, provideMockBackend } from '../../testing/activity-fixtures'
import { MeetingDescriptionComponent } from './meeting-description.component'

it('opens a desktop image by keyboard without navigating the webview', async () => {
  const backend = new MockBackendTransport()
  const src = 'https://127.0.0.1:1/map.png'
  const before = location.href
  const { container } = await render(MeetingDescriptionComponent, {
    inputs: { blocks: [{ kind: 'image', src, alt: 'Map' }] },
    providers: [
      provideMockBackend(backend),
      { provide: RuntimeEnvironmentService, useValue: { isTauri: (): boolean => true } },
    ],
  })

  const button = screen.getByRole('button', { name: 'Open image in browser' })
  expect(container.querySelector('img, [src], [href], [target], [rel]')).toBeNull()
  button.focus()
  expect(backend.openedUrls).toEqual([])
  await userEvent.keyboard('{Enter}')
  expect(backend.openedUrls).toEqual([src])
  await userEvent.keyboard(' ')
  expect(backend.openedUrls).toEqual([src, src])
  expect(location.href).toBe(before)
})
