/// <reference types="@vitest/browser-playwright" />
// The dropdown arrows `styles.scss` draws in place of Material's triangles, in a real browser:
// Material turns some of its own elements while open, so only the turns together say where one points.
import { provideNativeDateAdapter } from '@angular/material/core'
import { MatDatepickerModule } from '@angular/material/datepicker'
import { MatFormFieldModule } from '@angular/material/form-field'
import { MatSelectModule } from '@angular/material/select'
import { render } from '@testing-library/angular'
import { expect, it } from 'vitest'

function angleOf(transform: string): number {
  if (transform === 'none') return 0
  const { a, b } = new DOMMatrix(transform)
  return (Math.atan2(b, a) * 180) / Math.PI
}

/** How far the drawn glyph is turned, its pseudo-element's turn and its elements' together. */
function turn(root: Element, selector: string, pseudo: '::before' | '::after'): number {
  const element = root.querySelector(selector)
  if (!element) throw new Error(`${selector} must render`)
  const glyph = getComputedStyle(element, pseudo)
  expect(glyph.content).toBe('"expand_more"')
  let angle = (glyph.rotate === 'none' ? 0 : parseFloat(glyph.rotate)) + angleOf(glyph.transform)
  for (let at: Element | null = element; at && at !== root; at = at.parentElement) {
    angle += angleOf(getComputedStyle(at).transform)
  }
  return Math.abs(Math.round(angle)) % 360
}

it('turns a select arrow up while it is open and down again once it closes', async () => {
  const { container } = await render(
    `<mat-form-field><mat-select><mat-option value="a">A</mat-option></mat-select></mat-form-field>`,
    { imports: [MatFormFieldModule, MatSelectModule] }
  )
  const arrow = () => turn(container, '.mat-mdc-select-arrow', '::before')
  const trigger = container.querySelector<HTMLElement>('.mat-mdc-select-trigger')
  if (!trigger) throw new Error('the select must render')

  expect(arrow()).toBe(0)
  trigger.click()
  await expect.poll(arrow).toBe(180)
  // Still so once every transition has ended.
  await Promise.all(document.getAnimations().map(animation => animation.finished))
  expect(arrow()).toBe(180)

  document.querySelector<HTMLElement>('mat-option')?.click()
  await expect.poll(arrow).toBe(0)
})

it('turns the calendar period arrow up while the years show', async () => {
  const { container } = await render(`<mat-calendar />`, {
    imports: [MatDatepickerModule],
    providers: [provideNativeDateAdapter()],
  })
  const arrow = () => turn(container, '.mat-calendar-period-button .mdc-button__label', '::after')
  const period = container.querySelector<HTMLElement>('.mat-calendar-period-button')
  if (!period) throw new Error('the calendar must render')

  expect(arrow()).toBe(0)
  period.click()
  await expect.poll(arrow).toBe(180)
})
