/// <reference types="@vitest/browser-playwright" />
import { TestBed } from '@angular/core/testing'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { page, userEvent } from 'vitest/browser'
import type {
  ProviderConfigCheckResponseDto,
  ProviderConfigSaveRequestDto,
  ProviderConfigSaveResponseDto,
  ProviderConfigSnapshotDto,
} from '../../../generated/activity'
import { RuntimeEnvironmentService } from '../../../services/backend/runtime-environment.service'
import { ConnectionSettings } from '../../../services/connection-settings.service'
import { BackendFailure } from '../../../services/backend/backend-failure'
import { providerInfo, providersResponse } from '../../../testing/activity-fixtures'
import { openApp } from '../../../testing/app'
import { waitForLayout } from '../../../testing/layout'
import { SettingsSourcePaneComponent } from './settings-source-pane.component'

const snapshot: ProviderConfigSnapshotDto = {
  revision: 'r1',
  kinds: [],
  connections: providerInfo.map(({ connection, label }) => ({
    connection,
    label,
    fields: [
      {
        shape: 'bool',
        key: 'enabled',
        label: 'Enabled',
        required: false,
        isSet: false,
      },
      {
        shape: 'secret',
        key: 'apiToken',
        label: 'API token',
        valueType: 'password',
        required: true,
        isSet: true,
        stored: { kind: 'sealed', store: 'os' },
      },
    ],
  })),
}

const saved: ProviderConfigSaveResponseDto = { snapshot, providersResponse, installed: null }
const label = page.getByRole('textbox', { name: 'Label', exact: true })
const save = page.getByRole('button', { name: 'Save settings' })

type Save = (request: ProviderConfigSaveRequestDto) => Promise<ProviderConfigSaveResponseDto>
type Check = (request: ProviderConfigSaveRequestDto) => Promise<ProviderConfigCheckResponseDto>
type Load = () => Promise<ProviderConfigSnapshotDto>

const loadProviderConfig = vi.fn<Load>()
const saveProviderConfig = vi.fn<Save>()
const checkProviderConfig = vi.fn<Check>()

async function openSource(): Promise<void> {
  loadProviderConfig.mockReset().mockResolvedValue(snapshot)
  saveProviderConfig.mockReset().mockResolvedValue(saved)
  checkProviderConfig.mockReset().mockResolvedValue({ issues: [] })
  TestBed.overrideComponent(SettingsSourcePaneComponent, {
    add: {
      providers: [
        { provide: RuntimeEnvironmentService, useValue: { isTauri: (): boolean => true } },
        {
          provide: ConnectionSettings,
          useValue: {
            loadProviderConfig,
            saveProviderConfig,
            checkProviderConfig,
          },
        },
      ],
    },
  })
  await TestBed.compileComponents()
  await openApp('/timeline?settings=jira%2Fdefault')
  await expect.element(label).toHaveValue('Jira')
  await waitForLayout()
  expect(loadProviderConfig).toHaveBeenCalledTimes(1)
}

describe('editing a source in Chromium', () => {
  afterEach(() => localStorage.clear())

  it('accepts Enter for the selected source while the previous save is out', async () => {
    await page.viewport(1280, 720)
    await openSource()
    let finish = (): void => undefined
    saveProviderConfig.mockImplementationOnce(
      () => new Promise(resolve => (finish = (): void => resolve(saved)))
    )
    await label.fill('First')
    await userEvent.keyboard('{Enter}')
    await expect.poll(() => saveProviderConfig.mock.calls.length).toBe(1)
    await expect.element(label).toBeDisabled()
    try {
      await page
        .getByRole('navigation', { name: 'Settings sections' })
        .getByRole('button', { name: /This computer/ })
        .click()
      await expect.element(label).toHaveValue('This computer')
      await label.fill('Second')
      await expect.element(save).toBeEnabled()
      await userEvent.keyboard('{Enter}')
      await expect.poll(() => saveProviderConfig.mock.calls.length).toBe(2)
      expect(saveProviderConfig.mock.calls.map(([r]) => [r.connection.source, r.label])).toEqual([
        ['jira', 'First'],
        ['git', 'Second'],
      ])
    } finally {
      finish()
    }
    await expect.element(label).toHaveValue('This computer')
  })

  it('does not send an applied edit again on Enter after losing its reply', async () => {
    await page.viewport(1280, 720)
    await openSource()
    let writes = 0
    saveProviderConfig.mockImplementation(request => {
      writes++
      loadProviderConfig.mockResolvedValue({
        ...snapshot,
        revision: 'r2',
        connections: snapshot.connections.map(row =>
          row.connection.source === request.connection.source
            ? { ...row, label: request.label ?? row.label }
            : row
        ),
      })
      return Promise.reject(new BackendFailure('internal', 'Lost reply.'))
    })
    await label.fill('Office')
    await userEvent.keyboard('{Enter}')
    await expect.poll(() => loadProviderConfig.mock.calls.length).toBe(2)
    await expect.element(label).toHaveValue('Office')
    await expect.element(save).toBeDisabled()
    await label.click()
    await userEvent.keyboard('{Enter}')
    expect(writes).toBe(1)
    expect(saveProviderConfig).toHaveBeenCalledTimes(1)
  })

  it('ignores a conflict from the blur just before Save while its reply is pending', async () => {
    await page.viewport(1280, 720)
    await openSource()
    let check = (_: ProviderConfigCheckResponseDto): void => undefined
    const held = new Promise<ProviderConfigCheckResponseDto>(resolve => (check = resolve))
    checkProviderConfig.mockReturnValueOnce(held)
    let finish = (): void => undefined
    saveProviderConfig.mockImplementationOnce(
      () => new Promise(resolve => (finish = (): void => resolve(saved)))
    )
    await label.fill('Office')
    await save.click()
    try {
      expect(checkProviderConfig).toHaveBeenCalledTimes(1)
      expect(saveProviderConfig).toHaveBeenCalledTimes(1)
      check({ issues: [{ field: { kind: 'label' }, problem: 'changed', message: 'Changed.' }] })
      await held
      await waitForLayout()
      expect(loadProviderConfig).toHaveBeenCalledTimes(1)
      await expect.element(label).toBeDisabled()
      await expect.element(label).toHaveValue('Office')
    } finally {
      finish()
    }
    await expect.element(label).toBeEnabled()
  })

  it('keeps an opaque replacement masked and waits for a decision after a lost reply', async () => {
    await page.viewport(1280, 720)
    await openSource()
    const token = page.getByLabelText('API token', { exact: true })
    await expect.element(token).toHaveValue('')
    await token.fill('replacement')
    saveProviderConfig.mockImplementationOnce(() => {
      loadProviderConfig.mockResolvedValue({ ...snapshot, revision: 'r2' })
      checkProviderConfig.mockResolvedValue({
        issues: [
          { field: { kind: 'value', key: 'apiToken' }, problem: 'changed', message: 'Changed.' },
        ],
      })
      return Promise.reject(new BackendFailure('internal', 'Lost reply.'))
    })
    await userEvent.keyboard('{Enter}')
    await expect.element(page.getByRole('button', { name: 'Keep my changes' })).toBeVisible()
    expect(loadProviderConfig).toHaveBeenCalledTimes(2)
    expect(checkProviderConfig.mock.lastCall?.[0].basedOn).toBe('r1')
    await expect.element(token).toHaveAttribute('type', 'password')
    await expect.element(token).toHaveValue('replacement')
    await expect.element(token).toHaveAccessibleDescription(/Changed.*Now: set/)
    expect(document.body.textContent).not.toContain('replacement')
    await expect.element(save).toBeDisabled()
    await token.click()
    await userEvent.keyboard('{Enter}')
    expect(saveProviderConfig).toHaveBeenCalledTimes(1)
    await page.getByRole('button', { name: 'Discard' }).click()
    await expect.element(token).toHaveValue('')
  })

  it('keeps focus on Tab, explains an invalid field and keeps actions reachable on resize', async () => {
    await page.viewport(1280, 560)
    await openSource()
    checkProviderConfig.mockResolvedValue({
      issues: [{ field: { kind: 'label' }, problem: 'invalid', message: 'Choose another label.' }],
    })
    await label.fill('Draft')
    await userEvent.keyboard('{Tab}')
    const toggle = page.getByRole('switch', { name: 'Enabled' })
    await expect.element(toggle).toHaveFocus()
    await expect.element(label).toHaveAccessibleDescription(/Choose another label/)
    await expect.element(save).toBeDisabled()
    await userEvent.keyboard('{Shift>}{Tab}{/Shift}{Enter}')
    expect(saveProviderConfig).not.toHaveBeenCalled()
    checkProviderConfig.mockResolvedValue({ issues: [] })
    await label.fill('Office')
    await userEvent.keyboard('{Tab} ')
    await expect.element(toggle).toBeChecked()
    await expect.element(save).toBeEnabled()

    for (const width of [1280, 390]) {
      await page.viewport(width, 700)
      if (width === 390) {
        await expect
          .element(page.getByRole('region', { name: 'Settings', exact: true }))
          .toBeVisible()
      }
      await waitForLayout()
      await expect.element(label).toHaveValue('Office')
      await expect.element(toggle).toBeChecked()
      const actions = page.getByRole('region', { name: 'Source actions' }).element()
      expect(actions.scrollWidth).toBeLessThanOrEqual(actions.clientWidth + 1)
      const box = save.element().getBoundingClientRect()
      expect(box.right).toBeLessThanOrEqual(width)
      expect(box.bottom).toBeLessThanOrEqual(700)
    }
  })
})
