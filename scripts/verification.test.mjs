import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { setTimeout } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { parse } from 'yaml'

function workflow(name) {
  return parse(readFileSync(new URL(`../.github/workflows/${name}.yml`, import.meta.url), 'utf8'))
}

const { scripts } = JSON.parse(readFileSync(new URL('../package.json', import.meta.url)))
const { jobs: linux } = workflow('linux')
const { jobs: release } = workflow('release')

test('the required Linux check runs even on failure and covers every job', () => {
  const { check, ...jobs } = linux
  assert.equal(check.name, undefined)
  assert.equal(check.if, 'always()')
  assert.deepEqual([...check.needs].sort(), Object.keys(jobs).sort())
  assert.deepEqual(check.permissions, {})
  for (const [group, job] of Object.entries(jobs)) {
    if (group !== 'preflight') assert.equal(job.needs, 'preflight')
    assert(job.steps.some(step => step.run?.endsWith(`pnpm verify:${group}`)))
    const last = job.steps.at(-1)
    assert.equal(last.if, 'always()')
    assert.match(last.run, /git status --porcelain/)
  }
})

test('preflight checks documentation without generating it', () => {
  assert.equal(
    scripts['verify:docs'],
    'node --test scripts/docs.test.mjs && pnpm run cli:reference:check'
  )
  assert.equal(
    scripts['cli:reference:check'],
    'cargo test --locked -p cli --bin activity-log tests::reference::'
  )
  assert(scripts['verify:preflight'].split(' && ').includes('pnpm run verify:docs'))
  assert(scripts.verify.startsWith('pnpm run verify:preflight && '))
})

test('the checked dashboard build uses production inputs without regeneration', () => {
  assert(scripts['verify:dashboard'].endsWith('pnpm run dashboard:build:checked'))
  assert.equal(scripts['dashboard:build:checked'], 'pnpm --dir dashboard run build:tauri')
  const dashboard = JSON.parse(readFileSync(new URL('../dashboard/package.json', import.meta.url)))
  assert.equal(dashboard.scripts['build:tauri'], 'ng build --configuration production')
})

test('both Clippy feature sets run on every verification platform', () => {
  const commands = [
    'cargo clippy --locked --workspace --all-targets -- -D warnings',
    'cargo clippy --locked --workspace -- -D warnings',
  ]
  assert.deepEqual([scripts['rust:clippy'], scripts['rust:clippy:production']], commands)
  assert(
    scripts['verify:backend'].startsWith(
      'pnpm run rust:clippy && pnpm run rust:clippy:production && '
    )
  )
  for (const job of [workflow('windows').jobs.check, workflow('macos').jobs['secret-store']]) {
    const runs = job.steps.map(step => step.run)
    assert.deepEqual(
      runs.filter(run => commands.includes(run)),
      commands
    )
  }
})

test('only a prepared tag and SHA can start release builds and native checks', () => {
  for (const [id, file] of Object.entries({
    build: 'desktop-build',
    windows: 'windows',
    macos: 'macos',
  })) {
    const job = release[id]
    assert.equal(job.needs, 'prepare')
    assert.equal(job.if, "needs.prepare.outputs.tag != '' && needs.prepare.outputs.sha != ''")
    assert.equal(job.uses, `./.github/workflows/${file}.yml`)
    assert.equal(job.with.release_sha, '${{ needs.prepare.outputs.sha }}')
    assert.equal(job.secrets, undefined)
    assert.equal(job['continue-on-error'], undefined)
    const native = workflow(file)
    assert.equal(native.on.workflow_call.inputs.release_sha.required, true)
    assert('workflow_dispatch' in native.on)
    const [target] = Object.values(native.jobs)
    const checkout = target.steps.find(step => step.run === 'bash scripts/checkout-release.sh')
    assert.equal(checkout.if, 'inputs.release_sha')
    assert.equal(checkout.shell, 'bash')
    assert.equal(checkout.env.RELEASE_SHA, '${{ inputs.release_sha }}')
  }
})

test('both signing paths require successful builds and both native checks', () => {
  for (const [id, condition] of Object.entries({
    assemble: "github.ref == 'refs/heads/main'",
    'assemble-disposable': "github.ref != 'refs/heads/main' && inputs.dry_run",
  })) {
    const job = release[id]
    assert.deepEqual([...job.needs].sort(), ['build', 'macos', 'prepare', 'windows'])
    assert.equal(job.if, condition)
    assert.equal(job['continue-on-error'], undefined)
    assert.equal(job.secrets, undefined)
  }
})

const posix = { skip: process.platform === 'win32' }
test('Linux verifies the dashboard only after resolving full Chromium', posix, t => {
  const { steps } = linux.dashboard
  const install = steps.findIndex(step => step.run?.includes('playwright install'))
  assert(install >= 0 && install < steps.findIndex(step => step.run === 'pnpm verify:dashboard'))
  const setup = steps[install]
  assert.equal(setup['working-directory'], 'dashboard')
  assert.equal(setup.shell, 'bash')
  assert.equal(setup.if, undefined)
  assert.equal(setup['continue-on-error'], undefined)

  const cwd = mkdtempSync(join(tmpdir(), 'chromium-'))
  t.after(() => rmSync(cwd, { recursive: true, force: true }))
  const browser = join(cwd, 'full chromium')
  const blocked = join(cwd, 'not-executable')
  writeFileSync(browser, '', { mode: 0o755 })
  writeFileSync(blocked, '', { mode: 0o644 })
  const fixture = `
    pnpm() {
      [[ "$*" == "exec playwright install --with-deps --no-shell chromium" ]] || return 90
      installed=yes
      return "$INSTALL"
    }
    node() {
      [[ "$installed" == yes && "$*" == "-p require('playwright').chromium.executablePath()" ]] || return 91
      printf '%s\\n' "$BROWSER"
      return "$RESOLVE"
    }
    ${setup.run}
  `
  for (const [path, installStatus, resolveStatus, expected] of [
    [browser, 19, 0, 19],
    [browser, 0, 17, 17],
    ['', 0, 0, 1],
    [join(cwd, 'missing'), 0, 0, 1],
    [blocked, 0, 0, 1],
    [cwd, 0, 0, 1],
    [browser, 0, 0, 0],
  ]) {
    const file = join(cwd, 'env')
    rmSync(file, { force: true })
    const result = spawnSync('/bin/bash', ['-eo', 'pipefail', '-c', fixture], {
      cwd,
      env: {
        PATH: cwd,
        GITHUB_ENV: file,
        BROWSER: path,
        INSTALL: installStatus,
        RESOLVE: resolveStatus,
      },
    })
    assert.equal(result.status, expected, path)
    if (expected === 0) assert.equal(readFileSync(file, 'utf8'), `CHROME_BIN=${browser}\n`)
    else assert.equal(existsSync(file), false)
  }
})

test(
  'prepared checkout refuses invalid inputs before fetch and a different parent before checkout',
  posix,
  () => {
    const helper = fileURLToPath(new URL('./checkout-release.sh', import.meta.url))
    const tip = 'a'.repeat(40)
    const parent = 'b'.repeat(40)
    // Simulate a repository where the parent can also be checked out successfully.
    const fixture = `
    git() {
      echo "$1" >&2
      case "$1" in
        fetch|checkout) return 0 ;;
        rev-parse)
          if [ "$3" = FETCH_HEAD ]; then echo "$FETCHED"; else echo "$RESULT"; fi
          return "$PARSE_STATUS" ;;
        *) exit 99 ;;
      esac
    }
    source "$1"
  `
    const fetched = 'fetch\nrev-parse\n'
    const checked = fetched + 'checkout\nrev-parse\n'
    for (const [sha, head, result, parseStatus, status, trace] of [
      [tip, tip, tip, 0, 0, checked],
      ['', '', '', 0, 1, ''],
      ['bad', 'bad', 'bad', 0, 1, ''],
      [parent, tip, parent, 0, 1, fetched],
      [tip, tip, parent, 0, 1, checked],
      [tip, tip, tip, 21, 21, fetched],
    ]) {
      const run = spawnSync('/bin/bash', ['-c', fixture, 'test', helper], {
        encoding: 'utf8',
        env: {
          PATH: '/nonexistent',
          RUNNER_TEMP: '/fixture',
          RELEASE_SHA: sha,
          FETCHED: head,
          RESULT: result,
          PARSE_STATUS: String(parseStatus),
        },
      })
      assert.equal(run.status, status, run.stderr)
      assert.equal(run.stderr, trace)
    }
  }
)

// Exercise concurrently with a stand-in for pnpm so the tests cannot recurse.
const runner = fileURLToPath(new URL('./verify.mjs', import.meta.url))
async function verify(t, fail = '', signal = '') {
  const cwd = mkdtempSync(join(tmpdir(), 'verify-'))
  t.after(() => rmSync(cwd, { recursive: true, force: true }))
  writeFileSync(
    join(cwd, 'pnpm'),
    `#!/bin/sh
echo "$2" >> events
if [ "$HOLD" ]; then
  touch "$2"
  exec sleep 15
fi
if [ "$2" = "$FAIL" ]; then exit 19; fi
`,
    { mode: 0o755 }
  )
  const child = spawn(process.execPath, [runner], {
    cwd,
    env: { ...process.env, PATH: `${cwd}:${process.env.PATH}`, FAIL: fail, HOLD: signal },
    stdio: 'ignore',
    timeout: 10000,
  })
  const closed = once(child, 'close')
  if (signal) {
    while (
      child.exitCode === null &&
      child.signalCode === null &&
      !['backend', 'dashboard'].every(group => existsSync(join(cwd, `verify:${group}`)))
    ) {
      await setTimeout(10)
    }
    assert(child.kill(signal))
  }
  const [code] = await closed
  return { code, events: readFileSync(join(cwd, 'events'), 'utf8').trim().split('\n') }
}

test('the dashboard and ordered Rust chain must both succeed', posix, async t => {
  for (const fail of ['', 'verify:backend', 'verify:desktop', 'verify:dashboard']) {
    const { code, events } = await verify(t, fail)
    assert.equal(code, fail ? 1 : 0)
    assert(events.includes('verify:dashboard'))
    assert.deepEqual(
      events.filter(event => event !== 'verify:dashboard'),
      fail === 'verify:backend' ? ['verify:backend'] : ['verify:backend', 'verify:desktop']
    )
  }
})

test('interruption cannot report success or start the desktop tests', posix, async t => {
  for (const [signal, status] of Object.entries({ SIGINT: 130, SIGTERM: 143 })) {
    const { code, events } = await verify(t, '', signal)
    assert.equal(code, status)
    assert(!events.includes('verify:desktop'))
  }
})
