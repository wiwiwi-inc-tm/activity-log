import { describe, expect, it } from 'vitest'
import type { UpdateState } from '../../generated/activity'
import { updateInfoOf, updateOffer } from '../../testing/activity-fixtures'
import { isInstallUpdateAnswer, isUpdateInfo } from './update-info'

const AT = '2026-12-11T09:00:00Z'

/** Every state the desktop app sends, as core serializes it (`core/src/ts/tests.rs`). */
const STATES: readonly UpdateState[] = [
  { state: 'off', reason: 'devProfile' },
  { state: 'off', reason: 'notBundled' },
  { state: 'checking', offer: null },
  { state: 'checking', offer: updateOffer },
  { state: 'upToDate', checkedAt: AT },
  { state: 'available', offer: updateOffer, checkedAt: AT },
  { state: 'checkFailed', failure: 'offline', offer: null, at: AT },
  {
    state: 'checkFailed',
    failure: 'busy',
    offer: { ...updateOffer, delivery: 'releasePage' },
    at: AT,
  },
  { state: 'confirming', offer: { ...updateOffer, delivery: 'systemPackage' } },
  { state: 'downloading', offer: updateOffer, receivedBytes: 1024, totalBytes: 4096 },
  { state: 'downloading', offer: updateOffer, receivedBytes: 0, totalBytes: null },
  { state: 'installing', offer: updateOffer },
  { state: 'installFailed', failure: 'packageManagerRefused', offer: updateOffer },
]

describe('isUpdateInfo', () => {
  it.each(STATES)('reads $state', state => {
    expect(isUpdateInfo(updateInfoOf(state, 7))).toBe(true)
  })

  it.each([
    ['an unknown state', { state: 'paused' }],
    ['an unknown reason', { state: 'off', reason: 'policy' }],
    ['an offer left out where it is null', { state: 'checking' }],
    ['an available state without its offer', { state: 'available', offer: null, checkedAt: AT }],
    ['an unknown failure', { state: 'checkFailed', failure: 'nope', offer: null, at: AT }],
    ['an unknown delivery', { state: 'installing', offer: { ...updateOffer, delivery: 'store' } }],
    [
      'a release page that is no web link',
      { state: 'installing', offer: { ...updateOffer, releasePage: 'file:///etc/passwd' } },
    ],
    [
      'a negative byte count',
      { state: 'downloading', offer: updateOffer, receivedBytes: -1, totalBytes: null },
    ],
    [
      'a total left out where it is null',
      { state: 'downloading', offer: updateOffer, receivedBytes: 0 },
    ],
  ])('refuses %s', (_, state) => {
    expect(isUpdateInfo({ installed: '1.3.0', revision: 1, state })).toBe(false)
  })

  it('refuses a revision that is no count, and a missing installed version', () => {
    const state = { state: 'upToDate', checkedAt: AT }
    expect(isUpdateInfo({ installed: '1.3.0', revision: 1.5, state })).toBe(false)
    expect(isUpdateInfo({ installed: '1.3.0', revision: '2', state })).toBe(false)
    expect(isUpdateInfo({ revision: 1, state })).toBe(false)
  })
})

describe('isInstallUpdateAnswer', () => {
  it('reads both outcomes with the state they left', () => {
    const info = updateInfoOf({ state: 'available', offer: updateOffer, checkedAt: AT })
    expect(isInstallUpdateAnswer({ outcome: 'started', info })).toBe(true)
    expect(isInstallUpdateAnswer({ outcome: 'cancelled', info })).toBe(true)
  })

  it('refuses another outcome or an info it cannot read', () => {
    const info = updateInfoOf({ state: 'available', offer: updateOffer, checkedAt: AT })
    expect(isInstallUpdateAnswer({ outcome: 'declined', info })).toBe(false)
    expect(isInstallUpdateAnswer({ outcome: 'started', info: { ...info, state: null } })).toBe(
      false
    )
  })
})
