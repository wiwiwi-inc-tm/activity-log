import { describe, expect, it } from 'vitest'
import { updateInfoOf, updateOffer } from '../../testing/activity-fixtures'
import { isUpdateInfo } from './update-info'
import type { UpdateState } from '../../generated/activity'

const withNotes = { ...updateOffer, notes: '### Fixed\n- The week view keeps its hour' }

/** Every state the desktop app sends, as core serializes it (`core/src/ts/tests.rs`). */
const STATES: readonly UpdateState[] = [
  { state: 'off', reason: 'devProfile' },
  { state: 'off', reason: 'notBundled' },
  { state: 'idle', checkedAt: null },
  { state: 'idle', checkedAt: '2026-12-13T09:00:00Z' },
  { state: 'checking', offer: null },
  { state: 'checking', offer: updateOffer },
  { state: 'available', offer: updateOffer },
  { state: 'available', offer: withNotes },
  { state: 'downloading', offer: updateOffer, receivedBytes: 1024, totalBytes: 4096 },
  { state: 'downloading', offer: updateOffer, receivedBytes: 0, totalBytes: null },
  { state: 'ready', offer: { ...updateOffer, delivery: 'systemPackage' } },
  { state: 'installing', offer: updateOffer },
  { state: 'failed', failure: 'offline', offer: null },
  { state: 'failed', failure: 'installUncertain', offer: null },
  { state: 'failed', failure: 'packageManagerRefused', offer: withNotes },
]

/** What the desktop app sends with `offer` in an available state. */
const offering = (offer: unknown): unknown => ({
  installed: '1.3.0',
  revision: 1,
  state: { state: 'available', offer },
})

describe('isUpdateInfo', () => {
  it('rejects a retry offer while installer status is uncertain', () => {
    expect(
      isUpdateInfo(updateInfoOf({ state: 'failed', failure: 'installUncertain', offer: withNotes }))
    ).toBe(false)
  })

  it.each(STATES)('reads $state', state => {
    expect(isUpdateInfo(updateInfoOf(state, 7))).toBe(true)
  })

  it.each([
    ['empty', ''],
    ['blank', ' \n\t '],
    ['null', null],
    ['a number', 42],
    ['a list of blocks', [{ kind: 'paragraph', text: 'Fixed' }]],
  ])('refuses notes that are %s', (_, notes) => {
    expect(isUpdateInfo(offering({ ...updateOffer, notes }))).toBe(false)
  })

  it.each([
    ['without a release page', { version: '1.4.0', delivery: 'inPlace' }],
    ['with a release page that is no web link', { ...updateOffer, releasePage: 'file:///etc' }],
    ['with a blank version', { ...updateOffer, version: ' ' }],
    ['with a delivery the app does not know', { ...updateOffer, delivery: 'releasePage' }],
  ])('refuses an offer %s', (_, offer) => {
    expect(isUpdateInfo(offering(offer))).toBe(false)
  })

  it.each([
    ['an unknown state', { state: 'upToDate', checkedAt: '2026-12-13T09:00:00Z' }],
    ['an unknown reason', { state: 'off', reason: 'policy' }],
    ['an idle state without its check time', { state: 'idle' }],
    ['an offer left out where it is null', { state: 'checking' }],
    ['a ready state without its offer', { state: 'ready', offer: null }],
    ['an unknown failure', { state: 'failed', failure: 'timedOut', offer: null }],
    [
      'a negative byte count',
      { state: 'downloading', offer: updateOffer, receivedBytes: -1, totalBytes: null },
    ],
    [
      'a fractional byte count',
      { state: 'downloading', offer: updateOffer, receivedBytes: 1.5, totalBytes: 4 },
    ],
    [
      'a total left out where it is null',
      { state: 'downloading', offer: updateOffer, receivedBytes: 0 },
    ],
  ])('refuses %s', (_, state) => {
    expect(isUpdateInfo({ installed: '1.3.0', revision: 1, state })).toBe(false)
  })

  it('refuses a revision that is no count, and a missing installed version', () => {
    const state = { state: 'idle', checkedAt: null }
    expect(isUpdateInfo({ installed: '1.3.0', revision: 1.5, state })).toBe(false)
    expect(isUpdateInfo({ installed: '1.3.0', revision: '2', state })).toBe(false)
    expect(isUpdateInfo({ revision: 1, state })).toBe(false)
  })
})
