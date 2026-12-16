import { describe, expect, it } from 'vitest'
import type {
  ProviderConfigConnectionStateDto,
  ProviderConfigFieldStateDto,
} from '../../../generated/activity'
import {
  type BoolField,
  type DraftForm,
  type SourceDraft,
  draftOf,
  formOf,
  isSwitchOn,
  sameDraft,
  saveRequestOf,
  switchEdit,
} from './source-draft-request'

const fields: ProviderConfigFieldStateDto[] = [
  {
    key: 'baseUrl',
    label: 'Base URL',
    required: true,
    shape: 'single',
    valueType: 'url',
    isSet: true,
    value: 'https://jira.example.org',
  },
  {
    key: 'apiToken',
    label: 'API token',
    required: true,
    shape: 'secret',
    valueType: 'password',
    stored: { kind: 'sealed', store: 'os' },
    isSet: true,
  },
  {
    key: 'projects',
    label: 'Projects',
    required: false,
    shape: 'list',
    itemType: 'string',
    isSet: true,
    items: ['AL'],
  },
]

const work: ProviderConfigConnectionStateDto = {
  connection: { source: 'jira', name: 'work' },
  label: 'Work',
  fields,
}

const form = (changes: Partial<DraftForm> = {}): DraftForm => ({ ...formOf(work), ...changes })
/** The snapshot the drafts below were made against. */
const BASE = 'r1'
const draftFrom = (state: ProviderConfigConnectionStateDto, drafted: DraftForm): SourceDraft =>
  draftOf(state, drafted, BASE)

describe('drafts and the requests they make', () => {
  it('asks for nothing while the fields show what is saved', () => {
    expect(draftFrom(work, form())).toEqual({ basedOn: BASE, label: null, values: {}, lists: {} })
    expect(saveRequestOf(work, draftFrom(work, form()))).toBeNull()
  })

  it('keeps only what the user changed, and sends that for the draft’s connection', () => {
    const draft = draftFrom(
      work,
      form({
        label: ' Office ',
        values: { ...formOf(work).values, apiToken: null },
        lists: { projects: ['AL', ' ', 'OPS '] },
      })
    )

    expect(draft).toEqual({
      basedOn: BASE,
      label: 'Office',
      values: { apiToken: { kind: 'clear' } },
      lists: { projects: { kind: 'replace', items: ['AL', 'OPS'] } },
    })
    expect(saveRequestOf(work, draft)).toEqual({
      connection: { source: 'jira', name: 'work' },
      label: 'Office',
      values: [
        { key: 'apiToken', value: null },
        { key: 'projects', value: ['AL', 'OPS'] },
      ],
      basedOn: BASE,
    })
  })

  it('leaves a field changed elsewhere alone when the draft did not touch it', () => {
    const draft = draftFrom(
      work,
      form({ values: { ...formOf(work).values, apiToken: 'new-token' } })
    )
    // Another writer changed the URL; the draft only replaced the token.
    const changed: ProviderConfigConnectionStateDto = {
      ...work,
      fields: fields.map(field =>
        field.key === 'baseUrl' ? { ...field, value: 'https://jira2.example.org' } : field
      ),
    }

    expect(formOf(changed, draft).values['baseUrl']).toBe('https://jira2.example.org')
    expect(saveRequestOf(changed, draft)?.values).toEqual([{ key: 'apiToken', value: 'new-token' }])
  })

  it('omits a blank label, blank rows and untouched secrets while another edit is saved', () => {
    const draft = draftFrom(
      work,
      form({
        label: ' ',
        values: { ...formOf(work).values, apiToken: '  ' },
        lists: { projects: [' ', ' OPS ', ''] },
      })
    )
    expect(saveRequestOf(work, draft)).toEqual({
      connection: work.connection,
      basedOn: BASE,
      values: [{ key: 'projects', value: ['OPS'] }],
    })
  })

  it('keeps explicit none apart from reset, and a replacement apart from clear', () => {
    const draft = draftFrom(
      work,
      form({ values: { apiToken: '  replacement  ' }, lists: { projects: [' '] } })
    )
    expect(saveRequestOf(work, draft)).toEqual({
      connection: work.connection,
      basedOn: BASE,
      values: [
        { key: 'apiToken', value: 'replacement' },
        { key: 'projects', value: [] },
      ],
    })
    expect(draftFrom(work, formOf(work, draft))).toEqual(draft)
  })

  it('resets a configured list to its default', () => {
    const draft = draftFrom(work, form({ resets: new Set(['projects']) }))

    expect(draft.lists).toEqual({ projects: { kind: 'reset' } })
    expect(formOf(work, draft).resets).toEqual(new Set(['projects']))
    expect(saveRequestOf(work, draft)?.values).toEqual([{ key: 'projects', value: null }])
  })

  it('shows a draft’s edits over the saved settings', () => {
    const draft = draftFrom(
      work,
      form({ label: 'Office', values: { ...formOf(work).values, baseUrl: '' } })
    )

    expect(formOf(work, draft)).toMatchObject({
      label: 'Office',
      values: { baseUrl: '', apiToken: '' },
      lists: { projects: ['AL'] },
    })
  })

  it('takes a saved value with outer spaces, shown and not edited, as untouched', () => {
    const padded: ProviderConfigConnectionStateDto = {
      ...work,
      fields: fields.map(field =>
        field.key === 'baseUrl' && field.shape === 'single'
          ? { ...field, value: ' https://jira.example.org ' }
          : field
      ),
    }

    expect(saveRequestOf(padded, draftFrom(padded, formOf(padded)))).toBeNull()
  })

  it('tells drafts apart by what they ask, not by when they were made', () => {
    const draft = draftFrom(
      work,
      form({ label: 'Office', values: { ...formOf(work).values, baseUrl: '' } })
    )

    expect(sameDraft(draft, draftFrom(work, formOf(work, draft)))).toBe(true)
    expect(sameDraft(draft, { ...draft, label: 'Home' })).toBe(false)
    expect(sameDraft(draft, { ...draft, lists: { projects: { kind: 'reset' } } })).toBe(false)
    // The same edits against another snapshot are another draft: its check and its save differ.
    expect(sameDraft(draft, { ...draft, basedOn: 'r2' })).toBe(false)
  })
})

describe("a bool field's switch", () => {
  /** A `JIRA_INSECURE` field as the backend sends it: its saved text and what it reads as. */
  const insecure = (value: string | undefined, readsAs?: boolean): BoolField => ({
    key: 'JIRA_INSECURE',
    label: 'Jira Insecure',
    required: false,
    shape: 'bool',
    isSet: value !== undefined,
    value,
    ...(readsAs === undefined ? {} : { readsAs }),
  })
  const stateOf = (field: BoolField): ProviderConfigConnectionStateDto => ({
    connection: { source: 'jira', name: 'work' },
    label: 'Work',
    fields: [field],
  })

  it('shows what it was flipped to', () => {
    for (const field of [
      insecure(undefined),
      insecure('true', true),
      insecure('false', false),
      insecure('yes'),
    ]) {
      expect(isSwitchOn(field, switchEdit(field, true))).toBe(true)
      expect(isSwitchOn(field, switchEdit(field, false))).toBe(false)
    }
    expect(isSwitchOn(insecure(undefined))).toBe(false)
  })

  it('saves the edit a flip makes, as it is', () => {
    // U+FEFF is no space to the backend, so this does not read as true; JavaScript trims it.
    for (const field of [
      insecure(undefined),
      insecure('\uFEFFtrue'),
      insecure('true', true),
      insecure('false', false),
      insecure('yes'),
    ]) {
      const state = stateOf(field)
      for (const on of [true, false]) {
        const edit = switchEdit(field, on)
        const draft = draftOf(state, { ...formOf(state), switches: { JIRA_INSECURE: edit } }, 'r1')
        const request = saveRequestOf(state, draft)
        const values =
          edit.kind === 'untouched'
            ? undefined
            : [{ key: 'JIRA_INSECURE', value: edit.kind === 'replace' ? edit.value : null }]
        expect(request?.values).toEqual(values)
        expect(formOf(state, draft).switches['JIRA_INSECURE'] ?? { kind: 'untouched' }).toEqual(
          edit
        )
      }
    }
    expect(switchEdit(insecure('\uFEFFtrue'), true)).toEqual({ kind: 'replace', value: 'true' })
  })

  it('drops a switch replacement only when the reread confirms it is on', () => {
    const field = insecure(undefined)
    const before = stateOf(field)
    const draft = draftFrom(before, {
      ...formOf(before),
      switches: { JIRA_INSECURE: switchEdit(field, true) },
    })
    for (const saved of [insecure('true', true), insecure('yes'), insecure('false', false)]) {
      const after = stateOf(saved)
      const remaining = draftFrom(after, formOf(after, draft))
      expect(saveRequestOf(after, remaining)).toEqual(
        saved.readsAs ? null : saveRequestOf(before, draft)
      )
    }
  })

  it('shows a saved value as the backend reads it', () => {
    for (const [saved, readsAs, on] of [
      [' TRUE ', true, true],
      ['false', false, false],
      ['yes', undefined, false],
      [undefined, undefined, false],
    ] as const) {
      const field = insecure(saved, readsAs)
      expect(isSwitchOn(field, formOf(stateOf(field)).switches['JIRA_INSECURE'])).toBe(on)
    }
  })

  it('on stores true, unless the value already reads as true', () => {
    expect(switchEdit(insecure(' TRUE ', true), true)).toEqual({ kind: 'untouched' })
    for (const field of [insecure(undefined), insecure('false', false), insecure('yes')]) {
      expect(switchEdit(field, true)).toEqual({ kind: 'replace', value: 'true' })
    }
  })

  it('off clears a true, leaves unset or false as saved, and repairs a value that does not read', () => {
    expect(switchEdit(insecure('true', true), false)).toEqual({ kind: 'clear' })
    expect(switchEdit(insecure('yes'), false)).toEqual({ kind: 'clear' })
    for (const field of [
      insecure(undefined),
      insecure('false', false),
      insecure(' False ', false),
    ]) {
      expect(switchEdit(field, false)).toEqual({ kind: 'untouched' })
    }
  })
})
