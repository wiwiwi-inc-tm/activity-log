import { signal } from '@angular/core'
import { TestbedHarnessEnvironment } from '@angular/cdk/testing/testbed'
import { provideLocationMocks } from '@angular/common/testing'
import { TestBed } from '@angular/core/testing'
import { MatDialog } from '@angular/material/dialog'
import { MatTooltipHarness } from '@angular/material/tooltip/testing'
import { Router } from '@angular/router'
import { render, screen, within } from '@testing-library/angular'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { provideAppRouter } from '../../app.routes'
import {
  MockBackendTransport,
  provideMockBackend,
  updateInfoOf,
  updateOffer,
} from '../../testing/activity-fixtures'
import { ActivityViewStateService } from '../../services/activity-view-state.service'
import { BreakpointState } from '../../services/breakpoint-state.service'
import {
  REVEAL_DELAY_MS,
  SHORTCUT_HELP_DIALOG_ID,
  SHORTCUT_PLATFORM,
  ShortcutService,
} from '../../services/shortcut.service'
import { SettingsDialogLauncher } from '../settings-dialog/settings-dialog-launcher.service'
import { SidebarComponent } from './sidebar.component'

describe('SidebarComponent', () => {
  it('links the views, keeping the range and the day, and marks the current one', async () => {
    await render(SidebarComponent, {
      providers: [
        provideAppRouter(),
        provideLocationMocks(),
        {
          provide: ActivityViewStateService,
          useValue: { selectedDay: signal('2026-11-10') },
        },
        { provide: SettingsDialogLauncher, useValue: { open: vi.fn(), pageOpen: signal(false) } },
      ],
    })
    const router = TestBed.inject(Router)
    await router.navigateByUrl('/week/2026-11-10?q=review&from=2026-11-01&to=2026-11-14')

    const views = screen.getByRole('navigation', { name: 'Views' })
    const link = (name: string): HTMLElement => within(views).getByRole('link', { name })
    await vi.waitFor(() => expect(link('Week').getAttribute('aria-current')).toBe('page'))
    await vi.waitFor(() => {
      expect(link('Timeline').getAttribute('href')).toBe('/timeline?from=2026-11-01&to=2026-11-14')
      expect(link('Day').getAttribute('href')).toBe('/day/2026-11-10?from=2026-11-01&to=2026-11-14')
      expect(link('Timeline').getAttribute('aria-current')).toBeNull()
    })

    await userEvent.click(link('Day'))
    await vi.waitFor(() => expect(router.url).toBe('/day/2026-11-10?from=2026-11-01&to=2026-11-14'))
  })

  it('lays itself out as the shared breakpoint state says, as the source list does', async () => {
    const { container } = await render(SidebarComponent, {
      providers: [
        provideAppRouter(),
        provideLocationMocks(),
        { provide: ActivityViewStateService, useValue: { selectedDay: signal('2026-11-10') } },
        { provide: SettingsDialogLauncher, useValue: { open: vi.fn(), pageOpen: signal(false) } },
        { provide: BreakpointState, useValue: { phone: signal(false), rail: signal(true) } },
      ],
    })

    expect(container.querySelector('.sidebar')?.classList.contains('is-rail')).toBe(true)
  })

  it('keeps Settings out of what scrolls in a short window, in the rail too', async () => {
    const { container } = await render(SidebarComponent, {
      providers: [
        provideAppRouter(),
        provideLocationMocks(),
        { provide: ActivityViewStateService, useValue: { selectedDay: signal('2026-11-10') } },
        { provide: SettingsDialogLauncher, useValue: { open: vi.fn(), pageOpen: signal(false) } },
        { provide: BreakpointState, useValue: { phone: signal(false), rail: signal(true) } },
      ],
    })

    const scroller = container.querySelector('.sidebar-scroll')
    expect(scroller?.contains(screen.getByRole('navigation', { name: 'Views' }))).toBe(true)
    const settings = screen.getByRole('button', { name: 'Settings' })
    expect(scroller?.contains(settings)).toBe(false)
    expect(container.querySelector('.sidebar')?.contains(settings)).toBe(true)
  })

  describe('Keyboard shortcuts', () => {
    /** Shift pressed on its own and held: the tags show after `REVEAL_DELAY_MS`. */
    function holdShift(): void {
      document.body.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Shift', shiftKey: true, bubbles: true })
      )
    }

    const HINT = 'Hold Shift to see shortcuts, let go to use them'

    /**
     * The sidebar with the commands its entries run, as the shell's fallbacks give them, and the
     * help entry's tooltip, through Material's own harness.
     */
    async function renderSidebar(
      layout: { phone: boolean; rail: boolean },
      os: 'mac' | 'other' = 'mac'
    ): Promise<{ tooltip: () => Promise<MatTooltipHarness> }> {
      const { fixture } = await render(SidebarComponent, {
        providers: [
          provideAppRouter(),
          provideLocationMocks(),
          { provide: SHORTCUT_PLATFORM, useValue: { os, build: 'browser' } },
          { provide: ActivityViewStateService, useValue: { selectedDay: signal('2026-11-10') } },
          { provide: SettingsDialogLauncher, useValue: { open: vi.fn(), pageOpen: signal(false) } },
          {
            provide: BreakpointState,
            useValue: { phone: signal(layout.phone), rail: signal(layout.rail) },
          },
        ],
      })
      const shortcuts = TestBed.inject(ShortcutService)
      for (const id of ['view.list', 'view.day', 'view.workweek', 'view.week'] as const) {
        shortcuts.fallback(id, vi.fn())
      }
      shortcuts.fallback('app.settings', vi.fn())
      shortcuts.fallback('app.help', vi.fn())
      await fixture.whenStable()
      const loader = TestbedHarnessEnvironment.loader(fixture)
      return {
        tooltip: () => loader.getHarness(MatTooltipHarness.with({ selector: '.help-button' })),
      }
    }

    it('opens the help beside Settings, out of what scrolls, naming and showing its key', async () => {
      await renderSidebar({ phone: false, rail: false })
      const entry = screen.getByRole('button', {
        name: 'Keyboard shortcuts',
        description: HINT,
      })
      expect(entry.getAttribute('aria-keyshortcuts')).toBe('?')
      expect(document.querySelector('.sidebar-scroll')?.contains(entry)).toBe(false)
      expect(
        entry.closest('.sidebar-bottom')?.contains(screen.getByRole('button', { name: 'Settings' }))
      ).toBe(true)

      await userEvent.click(entry)
      const dialogs = TestBed.inject(MatDialog)
      expect(dialogs.getDialogById(SHORTCUT_HELP_DIALOG_ID)).toBeDefined()
      // A second click leaves it open: the entry opens the help, it does not toggle it.
      await userEvent.click(entry)
      expect(dialogs.openDialogs).toHaveLength(1)

      dialogs.getDialogById(SHORTCUT_HELP_DIALOG_ID)?.close()
      // As the help closes, focus goes back to the entry that opened it.
      await vi.waitFor(() => expect(document.activeElement).toBe(entry))
    })

    it('shows Shift at rest, as ⇧ on macOS, and its own key while Shift is held', async () => {
      await renderSidebar({ phone: false, rail: false })
      const tag = screen
        .getByRole('button', { name: 'Keyboard shortcuts' })
        .querySelector('app-key-tag')
      expect(tag?.textContent).toBe('⇧')
      expect(tag?.classList.contains('is-shown')).toBe(true)

      holdShift()
      await vi.waitFor(() => expect(tag?.textContent).toBe('?'))
      expect(tag?.classList.contains('is-shown')).toBe(true)
    })

    it('writes Shift out on other systems', async () => {
      await renderSidebar({ phone: false, rail: false }, 'other')
      const entry = screen.getByRole('button', { name: 'Keyboard shortcuts' })
      expect(entry.querySelector('app-key-tag')?.textContent).toBe('Shift')
    })

    it('is an icon in the rail, with its Shift tag, its hint saying no name twice', async () => {
      const { tooltip } = await renderSidebar({ phone: false, rail: true })
      const entry = screen.getByRole('button', { name: 'Keyboard shortcuts', description: HINT })
      expect(entry.getAttribute('aria-keyshortcuts')).toBe('?')
      expect(entry.querySelector('app-key-tag')?.classList.contains('is-shown')).toBe(true)

      const hint = await tooltip()
      expect(await hint.isDisabled()).toBe(false)
      await hint.show()
      expect(await hint.getTooltipText()).toBe(HINT)
    })

    it('says beside its label on wider screens that Shift shows the keys', async () => {
      const { tooltip } = await renderSidebar({ phone: false, rail: false })
      const hint = await tooltip()
      await hint.show()
      expect(await hint.getTooltipText()).toBe(HINT)
    })

    it('promises nothing where holding Shift shows no key: single keys off in the browser', async () => {
      localStorage.setItem('character-shortcuts', 'off')
      try {
        const { tooltip } = await renderSidebar({ phone: false, rail: false })
        const entry = screen.getByRole('button', { name: 'Keyboard shortcuts' })
        expect(entry.querySelector('app-key-tag')?.classList.contains('is-shown')).toBe(false)
        expect(await (await tooltip()).isDisabled()).toBe(true)
        holdShift()
        await new Promise(resolve => setTimeout(resolve, REVEAL_DELAY_MS + 50))
        expect(entry.querySelector('app-key-tag')?.classList.contains('is-shown')).toBe(false)
      } finally {
        localStorage.clear()
      }
    })

    it('names the rail’s entry by its tooltip where holding Shift shows no key', async () => {
      localStorage.setItem('character-shortcuts', 'off')
      try {
        const { tooltip } = await renderSidebar({ phone: false, rail: true })
        const hint = await tooltip()
        await hint.show()
        expect(await hint.getTooltipText()).toBe('Keyboard shortcuts')
      } finally {
        localStorage.clear()
      }
    })

    it('tags the views and Settings with their keys, shown only while Shift is held', async () => {
      await renderSidebar({ phone: false, rail: true })
      const views = screen.getByRole('navigation', { name: 'Views' })
      const tagOf = (element: HTMLElement): Element | null => element.querySelector('app-key-tag')
      const links = within(views).getAllByRole('link')
      const settings = screen.getByRole('button', { name: 'Settings' })
      expect(links.map(link => tagOf(link)?.textContent)).toEqual(['1', '2', '3', '4'])
      expect(tagOf(settings)?.textContent).toBe(',')
      const shown = (): boolean[] =>
        [...links, settings].map(element => tagOf(element)?.classList.contains('is-shown') ?? false)
      expect(shown().every(is => !is)).toBe(true)

      holdShift()
      await vi.waitFor(() => expect(shown().every(is => is)).toBe(true))
    })

    it('is not in the phone’s bottom bar, where Settings › General has it', async () => {
      await renderSidebar({ phone: true, rail: false })
      expect(screen.queryByRole('button', { name: 'Keyboard shortcuts' })).toBeNull()
    })
  })

  describe('the update', () => {
    const TOOLTIP = 'Update available: 1.4.0\nInstalled version: 1.3.0'

    async function renderWith(
      backend: MockBackendTransport,
      layout: { phone: boolean; rail: boolean }
    ): Promise<{ tooltip: () => Promise<MatTooltipHarness> }> {
      const { fixture } = await render(SidebarComponent, {
        providers: [
          provideAppRouter(),
          provideLocationMocks(),
          provideMockBackend(backend),
          { provide: ActivityViewStateService, useValue: { selectedDay: signal('2026-11-10') } },
          { provide: SettingsDialogLauncher, useValue: { open: vi.fn(), pageOpen: signal(false) } },
          {
            provide: BreakpointState,
            useValue: { phone: signal(layout.phone), rail: signal(layout.rail) },
          },
        ],
      })
      await fixture.whenStable()
      const loader = TestbedHarnessEnvironment.loader(fixture)
      return {
        tooltip: () => loader.getHarness(MatTooltipHarness.with({ selector: '.update-button' })),
      }
    }

    function offering(): MockBackendTransport {
      const backend = new MockBackendTransport()
      backend.updateInfo = updateInfoOf({ state: 'available', offer: updateOffer })
      return backend
    }

    it('shows only the icon beside Settings, its tooltip naming the version', async () => {
      const backend = offering()
      const { tooltip } = await renderWith(backend, { phone: false, rail: false })

      const button = screen.getByRole('button', { name: 'Download…' })
      expect(screen.queryByText('Activity Log 1.3.0')).toBeNull()
      const row = screen.getByRole('button', { name: 'Settings' }).parentElement
      expect(row?.lastElementChild?.contains(button)).toBe(true)
      const hint = await tooltip()
      await hint.show()
      expect(await hint.getTooltipText()).toBe(TOOLTIP)

      // The click shows the notes first; Download there starts the download.
      await userEvent.click(button)
      expect(await screen.findByRole('dialog', { name: 'Activity Log 1.4.0' })).toBeTruthy()
      expect(backend.updateCalls).toEqual([])
      await userEvent.click(screen.getByRole('button', { name: 'Download' }))
      await vi.waitFor(() =>
        expect(backend.updateCalls).toEqual([{ command: 'download', version: '1.4.0' }])
      )
    })

    it('is an icon row in the rail, below Settings, with the same tooltip', async () => {
      const { tooltip } = await renderWith(offering(), { phone: false, rail: true })

      const bottom = [
        ...(document.querySelector('.sidebar-bottom')?.querySelectorAll('button') ?? []),
      ]
      expect(
        bottom.map(button => button.getAttribute('aria-label') ?? button.textContent?.trim())
      ).toEqual([
        expect.stringContaining('Keyboard shortcuts'),
        expect.stringContaining('Settings'),
        'Download…',
      ])
      const hint = await tooltip()
      await hint.show()
      expect(await hint.getTooltipText()).toBe(TOOLTIP)
    })

    it.each([false, true])('shows an inert warning on initial read, rail %s', async rail => {
      const backend = offering()
      backend.updateInfo = updateInfoOf({
        state: 'failed',
        failure: 'installUncertain',
        offer: null,
      })
      const { tooltip } = await renderWith(backend, { phone: false, rail })
      const button = await screen.findByRole('button', { name: /^Update status uncertain/ })
      expect(button.getAttribute('aria-disabled')).toBe('true')
      expect(button.querySelector('mat-icon')?.textContent?.trim()).toBe('error')
      expect(button.querySelector('mat-progress-spinner')).toBeNull()
      const hint = await tooltip()
      await hint.show()
      expect(await hint.getTooltipText()).toBe(
        'Update status uncertain\nThe installer may still be running. Verify its status and the installed version. Further updates are blocked in this session.\nInstalled version: 1.3.0'
      )
      await userEvent.click(button)
      expect(backend.updateCalls).toEqual([])
      expect(screen.queryByRole('dialog')).toBeNull()
    })

    it('keeps a failed check visible on hover without an offer', async () => {
      const backend = new MockBackendTransport()
      backend.updateInfo = updateInfoOf({ state: 'failed', failure: 'offline', offer: null })
      const { tooltip } = await renderWith(backend, { phone: false, rail: false })
      const hint = await tooltip()
      await hint.show()
      expect(await hint.getTooltipText()).toContain("couldn't reach GitHub")
      expect(await hint.getTooltipText()).toContain('Installed version: 1.3.0')
      expect(backend.updateCalls).toEqual([])
    })

    it('hides the action without an offer and on a phone', async () => {
      const upToDate = new MockBackendTransport()
      upToDate.updateInfo = updateInfoOf({ state: 'idle', checkedAt: '2026-12-13T09:00:00Z' })
      await renderWith(upToDate, { phone: false, rail: false })
      expect(document.querySelector('.update-button')).toBeNull()
      expect(screen.queryByText('Activity Log 1.3.0')).toBeNull()
      TestBed.resetTestingModule()
      document.body.replaceChildren()

      await renderWith(offering(), { phone: true, rail: false })
      expect(document.querySelector('.update-button')).toBeNull()
    })

    it.each([
      ['with a known size, as how far it is', 1024, '50'],
      ['without a size, as running', null, null],
    ])('shows the download’s progress %s, and takes no click', async (_, totalBytes, valueNow) => {
      const backend = offering()
      backend.updateInfo = updateInfoOf({
        state: 'downloading',
        offer: updateOffer,
        receivedBytes: 512,
        totalBytes,
      })
      await renderWith(backend, { phone: false, rail: false })

      const button = screen.getByRole('button', {
        name: /^Downloading Activity Log 1\.4\.0/,
      })
      expect(button.getAttribute('aria-disabled')).toBe('true')
      const spinner = button.querySelector('mat-progress-spinner')
      expect(spinner?.getAttribute('mode')).toBe(
        totalBytes === null ? 'indeterminate' : 'determinate'
      )
      expect(spinner?.getAttribute('aria-valuenow')).toBe(valueNow)
      await userEvent.click(button)
      expect(backend.updateCalls).toEqual([])
      expect(screen.queryByRole('dialog')).toBeNull()
    })

    it('becomes Install once downloaded, which asks first: Cancel keeps it, Confirm installs', async () => {
      const backend = offering()
      backend.updateInfo = updateInfoOf({ state: 'ready', offer: updateOffer })
      await renderWith(backend, { phone: false, rail: false })

      const install = screen.getByRole('button', {
        name: 'Install and restart…',
      })
      expect(install.querySelector('mat-icon')?.textContent).toBe('install_desktop')

      await userEvent.click(install)
      await userEvent.click(await screen.findByRole('button', { name: 'Cancel' }))
      await vi.waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
      expect(backend.updateCalls).toEqual([])
      expect(
        screen.getByRole('button', {
          name: 'Install and restart…',
        })
      ).toBeTruthy()

      await userEvent.click(install)
      const confirm = await screen.findByRole('alertdialog', {
        name: 'Install Activity Log 1.4.0?',
      })
      expect(confirm.textContent).not.toContain('What’s new')
      await userEvent.click(within(confirm).getByRole('button', { name: 'Update and restart' }))
      await vi.waitFor(() =>
        expect(backend.updateCalls).toEqual([{ command: 'install', version: '1.4.0' }])
      )
      expect(
        await screen.findByRole('button', {
          name: /^Installing Activity Log 1\.4\.0/,
        })
      ).toBeTruthy()
    })
  })
})
