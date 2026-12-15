import { signal } from '@angular/core'
import { render, screen } from '@testing-library/angular'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { appConfig } from '../../app.config'
import { ActivityDataService } from '../../services/activity-data.service'
import { ActivityViewStateService } from '../../services/activity-view-state.service'
import type { DayKey } from '../../utils/local-day'
import { RangeFormComponent } from './range-form.component'

async function setup(): Promise<{
  dateFrom: ReturnType<typeof signal<DayKey | null>>
  dateTo: ReturnType<typeof signal<DayKey | null>>
  collect: ReturnType<typeof vi.fn<(since: string, until: string) => Promise<void>>>
  refresh: ReturnType<typeof vi.fn>
  editing: ReturnType<typeof signal<boolean>>
}> {
  const editing$ = signal(false)
  const refresh = vi.fn(() => Promise.resolve())
  const dateFrom = signal<DayKey | null>('2026-05-17')
  const dateTo = signal<DayKey | null>('2026-05-18')
  const collect = vi.fn<(since: string, until: string) => Promise<void>>(() => Promise.resolve())
  await render(RangeFormComponent, {
    providers: [
      {
        provide: ActivityViewStateService,
        useValue: {
          dateFrom,
          dateTo,
          setDateFrom: (day: DayKey | null): void => dateFrom.set(day),
          setDateTo: (day: DayKey | null): void => dateTo.set(day),
          setRangeEditing: (editing: boolean): void => editing$.set(editing),
        },
      },
      {
        provide: ActivityDataService,
        useValue: {
          collectShownRange: (): Promise<void> | null => {
            const [from, to] = [dateFrom(), dateTo()]
            return from !== null && to !== null ? collect(from, to) : null
          },
          isLoading: signal(false),
          refreshableRange: signal({ from: dateFrom(), to: dateTo() }),
          forceCollectShownRange: refresh,
        },
      },
      // The app's own providers: the date adapter is the one the app starts with.
      ...appConfig.providers,
    ],
  })
  return { dateFrom, dateTo, collect, refresh, editing: editing$ }
}

describe('RangeFormComponent', () => {
  it('shows the current range', async () => {
    await setup()

    expect(screen.getByLabelText('From date')).toHaveProperty('value', '17/05/2026')
    expect(screen.getByLabelText('To date')).toHaveProperty('value', '18/05/2026')
  })

  it('applies a typed date once the field is committed', async () => {
    const { dateFrom, dateTo } = await setup()
    const from = screen.getByLabelText('From date')

    await userEvent.clear(from)
    await userEvent.type(from, 'May 3, 2026')
    expect(dateFrom()).toBe('2026-05-17')
    await userEvent.tab()

    expect(dateFrom()).toBe('2026-05-03')
    expect(dateTo()).toBe('2026-05-18')
  })

  it('reads a typed date as day, month, year', async () => {
    const { dateFrom } = await setup()
    const from = screen.getByLabelText('From date')

    await userEvent.clear(from)
    await userEvent.type(from, '03/05/2026')
    await userEvent.tab()
    expect(dateFrom()).toBe('2026-05-03')

    await userEvent.clear(from)
    await userEvent.type(from, '13/05/2026')
    await userEvent.tab()
    expect(dateFrom()).toBe('2026-05-13')
  })

  it('opens the keypad for digits, and reads a date typed with its separator', async () => {
    const { dateFrom } = await setup()
    const from = screen.getByLabelText('From date')
    for (const field of [from, screen.getByLabelText('To date')]) {
      expect(field.getAttribute('inputmode')).toBe('decimal')
    }

    // The keypad's separator is the device's decimal sign: a point or a comma.
    for (const typed of ['3.5.2026', '3,5,2026']) {
      await userEvent.clear(from)
      await userEvent.type(from, typed)
      await userEvent.tab()
      expect(dateFrom()).toBe('2026-05-03')
      dateFrom.set('2026-05-17')
    }
  })

  it('reads a month by its name, and no date from digits with a time or zone after them', async () => {
    const { dateFrom } = await setup()
    const from = screen.getByLabelText('From date')

    await userEvent.clear(from)
    await userEvent.type(from, '3 May 2026')
    await userEvent.tab()
    expect(dateFrom()).toBe('2026-05-03')

    // The browser would read these month first, as 5 March; they are no date.
    for (const pasted of ['03/05/2026 GMT', '03/05/2026 9:00 AM']) {
      await userEvent.clear(from)
      await userEvent.type(from, pasted)
      await userEvent.tab()
      expect(dateFrom()).toBeNull()
    }
  })

  it('keeps a date being typed while the range changes under it, and says it is edited', async () => {
    const { dateFrom, editing } = await setup()
    const from = screen.getByLabelText('From date')

    await userEvent.clear(from)
    await userEvent.type(from, '01/05/20')
    expect(editing()).toBe(true)
    // Another collection's range comes while the field has focus.
    dateFrom.set('2026-04-01')
    await new Promise(resolve => setTimeout(resolve))
    expect(from).toHaveProperty('value', '01/05/20')

    await userEvent.click(document.body)
    await new Promise(resolve => setTimeout(resolve))
    expect(editing()).toBe(false)
  })

  it('collects the range on submit', async () => {
    const { collect } = await setup()

    await userEvent.click(screen.getByRole('button', { name: 'Collect activity' }))

    expect(collect).toHaveBeenCalledWith('2026-05-17', '2026-05-18')
  })

  it('explains refresh limits and never submits the ordinary Collect form on refresh', async () => {
    const { collect, refresh } = await setup()
    const button = await screen.findByRole('button', {
      name: 'Refresh visible range',
      description: /Access limits.*retry delays.*missing Figma files.*busy servers/,
    })
    await userEvent.click(button)
    expect(refresh).toHaveBeenCalledOnce()
    expect(collect).not.toHaveBeenCalled()
  })

  it('does not apply an uncommitted date edit when Refresh is activated', async () => {
    const { dateFrom, refresh } = await setup()
    const from = screen.getByLabelText('From date')
    await userEvent.clear(from)
    await userEvent.type(from, '12/05/2026')

    // Activate without moving focus, so the field itself has not committed the date.
    screen.getByRole('button', { name: 'Refresh visible range' }).click()
    expect(refresh).toHaveBeenCalledOnce()
    expect(dateFrom()).toBe('2026-05-17')
    expect(from).toHaveProperty('value', '12/05/2026')
  })

  it('collects with Enter in a date field', async () => {
    const { collect } = await setup()

    await userEvent.type(screen.getByLabelText('To date'), '{Enter}')

    expect(collect).toHaveBeenCalledWith('2026-05-17', '2026-05-18')
  })

  it('still collects when the range is inverted', async () => {
    const { collect } = await setup()
    const from = screen.getByLabelText('From date')

    await userEvent.clear(from)
    await userEvent.type(from, 'May 25, 2026')
    await userEvent.tab()
    await userEvent.click(screen.getByRole('button', { name: 'Collect activity' }))

    expect(collect).toHaveBeenCalledWith('2026-05-25', '2026-05-18')
  })
})
