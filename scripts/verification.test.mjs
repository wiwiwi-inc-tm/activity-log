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
const releaseWorkflow = workflow('release')
const { jobs: release } = releaseWorkflow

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
    assert.deepEqual(job.needs, ['prepare', 'validate'])
    assert.equal(job.if, "needs.prepare.outputs.tag != '' && needs.prepare.outputs.sha != ''")
    assert.equal(job.uses, `./.github/workflows/${file}.yml`)
    assert.equal(job.with.release_sha, '${{ needs.prepare.outputs.sha }}')
    assert.equal(job.secrets, undefined)
    assert.equal(job['continue-on-error'], undefined)
    assert.equal(job.with.release_input, '${{ needs.validate.outputs.approved }}')
    const native = workflow(file)
    assert.equal(native.on.workflow_call.inputs.release_input.required, true)
    assert.equal(native.on.workflow_call.inputs.release_sha.required, true)
    assert('workflow_dispatch' in native.on)
    assert.deepEqual(native.permissions, { contents: 'read' })
    const [target] = Object.values(native.jobs)
    assert.equal(target.if, undefined)
    assert.equal(target['continue-on-error'], undefined)
    for (const step of target.steps) assert.equal(step['continue-on-error'], undefined)
    const download = target.steps.find(step => step.uses?.startsWith('actions/download-artifact@'))
    assert.equal(
      download.with['artifact-ids'],
      "${{ fromJSON(inputs.release_input).id || 'invalid' }}"
    )
    assert.equal(download.if, 'inputs.release_sha')
    const unpack = target.steps.find(step =>
      step.run?.endsWith('scripts/release_artifacts.py input')
    )
    assert.equal(unpack.if, 'inputs.release_sha')
    assert.equal(unpack.env.APPROVED, '${{ inputs.release_input }}')
    const checkout = target.steps.find(step => step.run === 'bash scripts/checkout-release.sh')
    assert(target.steps.indexOf(download) < target.steps.indexOf(unpack))
    assert(target.steps.indexOf(unpack) < target.steps.indexOf(checkout))
    assert.equal(checkout.if, 'inputs.release_sha')
    assert.equal(checkout.shell, 'bash')
    assert.equal(checkout.env.RELEASE_SHA, '${{ inputs.release_sha }}')
  }
})

const mainCondition = "github.ref == 'refs/heads/main' && needs.validate.outputs.mode == 'main'"
const branchCondition =
  "github.ref != 'refs/heads/main' && inputs.dry_run && needs.validate.outputs.mode == 'disposable'"

function checkRelease(jobs) {
  assert.deepEqual(jobs.prepare.permissions, {
    contents: 'read',
    actions: 'read',
    'pull-requests': 'read',
  })
  const linuxGate = jobs.prepare.steps.find(step =>
    step.run?.includes('actions/workflows/linux.yml/runs')
  )
  assert.equal(linuxGate.if, "github.ref == 'refs/heads/main'")
  assert.match(
    linuxGate.run,
    /-f branch=main -f head_sha="\$GITHUB_SHA" -f event="\$event" -f per_page=1/
  )
  assert.equal(jobs.validate.needs, 'prepare')
  assert.equal(
    jobs.validate.if,
    "needs.prepare.outputs.tag != '' && needs.prepare.outputs.sha != ''"
  )
  assert.equal(jobs.validate.steps.at(-1).run, 'python3 scripts/release_artifacts.py validate')
  assert.equal(jobs.validate.outputs.mode, '${{ steps.check.outputs.mode }}')
  assert.equal(jobs.validate.outputs.approved, '${{ steps.check.outputs.approved }}')
  assert.equal(jobs.stage.outputs.staged, '${{ steps.record.outputs.staged }}')
  assert.equal(jobs.stage.steps.at(-1).run, 'python3 scripts/release_publish.py check-refs')
  assert.deepEqual(jobs.stage.needs, ['prepare', 'validate', 'build', 'windows', 'macos'])
  assert.deepEqual(jobs.publish.needs, [
    'prepare',
    'validate',
    'stage',
    'assemble-main',
    'verify-main',
    'check-main-refs',
  ])
  assert.equal(
    jobs.publish.if,
    "github.ref == 'refs/heads/main' && !inputs.dry_run && needs.validate.outputs.mode == 'main'"
  )
  assert.deepEqual(jobs.publish.permissions, { contents: 'write' })
  assert.deepEqual(jobs.publish.steps.at(-1).env, {
    GH_TOKEN: '${{ github.token }}',
  })
  assert.equal(jobs.publish.steps.at(-1).run, 'python3 scripts/release_publish.py publish')
  assert.equal(jobs.publish.steps.at(-2).run, 'python3 scripts/release_publish.py validate')
  assert.deepEqual(jobs.publish.env, jobs['verify-main'].env)
  for (const [id, job] of Object.entries(jobs)) {
    assert.equal(job.environment, id === 'sign-main' ? 'release' : undefined)
    assert.equal(job['continue-on-error'], undefined)
    assert.equal(job.secrets, undefined)
    if (
      ![
        'build',
        'windows',
        'macos',
        'validate',
        'sign-main',
        'sign-disposable',
        'publish',
      ].includes(id)
    )
      assert.equal(job.if, undefined)
    if (!['prepare', 'sign-main', 'sign-disposable', 'publish'].includes(id))
      assert.deepEqual(job.permissions, { contents: 'read' })
    const { steps, ...settings } = job
    assert.doesNotMatch(JSON.stringify(settings), /\bsecrets\b/i)
    for (const step of steps ?? []) {
      assert.equal(step['continue-on-error'], undefined)
      if (id !== 'prepare') assert.equal(step.if, undefined)
      if (step.uses?.startsWith('actions/checkout@'))
        assert.equal(step.with.ref, '${{ github.sha }}')
      const final = step === jobs['sign-main'].steps.at(-1) || step === jobs.publish.steps.at(-1)
      assert.doesNotMatch(
        JSON.stringify(final ? { ...step, env: undefined } : step),
        /\bsecrets\b/i
      )
    }
  }
  for (const [path, condition] of [
    ['main', mainCondition],
    ['disposable', branchCondition],
  ]) {
    const sign = jobs['sign-' + path]
    assert.deepEqual(sign.needs, ['prepare', 'validate', 'build', 'windows', 'macos', 'stage'])
    assert.equal(sign.if, condition)
    assert.deepEqual(sign.permissions, {})
    assert.equal(sign.steps.length, 4)
    assert.equal(sign['runs-on'], 'ubuntu-24.04')
    assert.deepEqual(sign.env, {
      APPROVED: '${{ needs.validate.outputs.approved }}',
      STAGED: '${{ needs.stage.outputs.staged }}',
    })
    assert.deepEqual(sign.outputs, { signed: '${{ steps.sign.outputs.signed }}' })
    assert.match(sign.steps[1].uses, /^actions\/download-artifact@[0-9a-f]{40}$/)
    assert.deepEqual(Object.keys(sign.steps[1].with).sort(), [
      'artifact-ids',
      'digest-mismatch',
      'merge-multiple',
      'path',
      'skip-decompress',
    ])
    assert.equal(sign.steps[1].with.path, '${{ runner.temp }}/stage-zip')
    assert.equal(
      sign.steps[1].with['artifact-ids'],
      "${{ fromJSON(needs.stage.outputs.staged).id || 'invalid' }}"
    )
    for (const step of sign.steps.filter((_, index) => index !== 1)) {
      assert.equal(step.uses, undefined)
      assert.match(step.run, /^\/usr\/bin\/python3 -I - <<'PY'/)
      assert.doesNotMatch(step.run, /checkout|check-update-files|pnpm |npm install|scripts\//)
    }
    for (const step of sign.steps.slice(0, -1)) assert.equal(step.env, undefined)
    assert.equal(sign.steps.at(-1).id, 'sign')
    assert.deepEqual(
      sign.steps.at(-1).env,
      path === 'main'
        ? {
            MODE: 'main',
            TAURI_SIGNING_PRIVATE_KEY: '${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}',
            TAURI_SIGNING_PRIVATE_KEY_PASSWORD: '${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}',
          }
        : { MODE: 'disposable' }
    )
    const assembly = jobs['assemble-' + path]
    const verification = jobs['verify-' + path]
    assert.deepEqual(assembly.needs, ['prepare', 'validate', 'stage', 'sign-' + path])
    assert.deepEqual(assembly.outputs, { candidate: '${{ steps.record.outputs.candidate }}' })
    assert.equal(assembly.steps.at(-1).run, 'python3 scripts/release_artifacts.py record-candidate')
    assert.equal(assembly.env.SIGNED, '${{ needs.sign-' + path + '.outputs.signed }}')
    assert.deepEqual(verification.needs, ['validate', 'stage', 'assemble-' + path])
    assert.deepEqual(verification.env, {
      ...sign.env,
      CANDIDATE: '${{ needs.assemble-' + path + '.outputs.candidate }}',
    })
    for (const job of [verification, ...(path === 'main' ? [jobs.publish] : [])]) {
      const download = job.steps.find(
        step => step.with?.path === '${{ runner.temp }}/candidate-zip'
      )
      assert.equal(download.with['artifact-ids'], "${{ fromJSON(env.CANDIDATE).id || 'invalid' }}")
    }
    assert.equal(
      jobs['check-' + path + '-refs'].steps.at(-1).run,
      'python3 scripts/release_publish.py check-refs'
    )
    assert.equal(verification.outputs, undefined)
    assert.equal(verification.steps.at(-1).run, 'python3 scripts/release_artifacts.py verify')
    assert.deepEqual(jobs['check-' + path + '-refs'].needs, ['validate', 'verify-' + path])
  }
}

test('Release prepares a draft from signed main without a second PR or a main push', () => {
  const inputs = releaseWorkflow.on.workflow_dispatch.inputs
  assert.equal(inputs.draft.default, true)
  assert.equal(inputs.dry_run.default, false)
  const steps = release.prepare.steps
  const source = steps.find(step => step.run?.includes('actions/workflows/linux.yml/runs'))
  assert.match(source.run, /commits\/\$GITHUB_SHA/)
  assert.match(source.run, /commit\.verification\.verified/)
  assert.match(source.run, /if \[\[ "\$verified" != true \]\]/)
  const prepare = steps.find(step => step.id === 'release')
  assert.match(prepare.run, /release\.py prepare --version "\$VERSION"/)
  assert.match(prepare.run, /git add -- Cargo\.toml Cargo\.lock\n/)
  assert.doesNotMatch(prepare.run, /git push|gh pr|GITHUB_REF/)
  assert.equal(release.validate.steps.at(-1).env.VERSION, '${{ inputs.version }}')
})

test('release permissions, native gates and separate keyless tails fail closed', () => {
  assert.deepEqual(releaseWorkflow.permissions, {})
  assert.equal(releaseWorkflow.env, undefined)
  assert.deepEqual(Object.keys(releaseWorkflow.on), ['workflow_dispatch'])
  checkRelease(release)
  for (const change of [
    jobs => jobs['sign-main'].needs.splice(3, 1),
    jobs => jobs['sign-disposable'].needs.splice(4, 1),
    jobs => (jobs['sign-main'].if = 'always()'),
    jobs => (jobs['sign-main'].steps[2].if = 'false'),
    jobs => (jobs['verify-main'].steps.at(-1).if = 'false'),
    jobs => (jobs['verify-main'].outputs = { candidate: 'forged' }),
    jobs => (jobs.publish.steps.at(-2).if = 'false'),
    jobs => (jobs['sign-main'].permissions = { contents: 'read' }),
    jobs => (jobs['sign-disposable'].steps[0].env = { TOKEN: '${{ secrets.TOKEN }}' }),
    jobs => (jobs.stage.if = 'always()'),
    jobs => (jobs.windows.secrets = 'inherit'),
    jobs => (jobs['verify-main']['continue-on-error'] = true),
    jobs => jobs['sign-main'].steps.push({ uses: 'actions/checkout@main' }),
    jobs => (jobs['sign-disposable'].environment = 'release'),
    jobs => (jobs.publish.if = mainCondition),
    jobs => (jobs.publish.env = { CANDIDATE: '${{ needs.verify-main.outputs.candidate }}' }),
  ]) {
    const changed = structuredClone(release)
    change(changed)
    assert.throws(() => checkRelease(changed), assert.AssertionError)
  }
})

test('release downloads use one raw immutable ID and no upload overwrites', () => {
  for (const name of ['release', 'desktop-build', 'macos', 'windows']) {
    for (const job of Object.values(workflow(name).jobs)) {
      for (const step of job.steps ?? []) {
        if (step.uses?.startsWith('actions/checkout@'))
          assert.equal(step.with['persist-credentials'], false)
        if (step.uses?.startsWith('actions/download-artifact@')) {
          assert.match(step.with['artifact-ids'], /\|\| 'invalid'/)
          assert.equal(step.with.name, undefined)
          assert.equal(step.with.pattern, undefined)
          assert.equal(step.with['merge-multiple'], true)
          assert.equal(step.with['skip-decompress'], true)
          assert.equal(step.with['digest-mismatch'], 'error')
        }
        if (step.uses?.startsWith('actions/upload-artifact@')) {
          assert(step.with.name.includes('${{ github.run_id }}-${{ github.run_attempt }}'))
          assert.equal(step.with.overwrite, undefined)
          assert.equal(step.with['if-no-files-found'], 'error')
        }
      }
    }
  }
})

test('release matrix emits one receipt per platform and a separate Linux checker', () => {
  const desktop = workflow('desktop-build')
  const build = desktop.jobs.build
  assert.deepEqual(
    build.strategy.matrix.include.map(item => item.role),
    ['linux', 'macos', 'windows']
  )
  const receipts = build.steps.find(step => step.id === 'receipts')
  assert.deepEqual(receipts.env.ROLE, '${{ matrix.role }}')
  assert.equal(receipts.env.ARTIFACT_ID, '${{ steps.installers.outputs.artifact-id }}')
  assert.equal(receipts.env.ARTIFACT_DIGEST, '${{ steps.installers.outputs.artifact-digest }}')
  assert.equal(receipts.env.CHECK_ID, '${{ steps.checker.outputs.artifact-id }}')
  assert.equal(receipts.env.CHECK_DIGEST, '${{ steps.checker.outputs.artifact-digest }}')
  assert.match(receipts.run, /release_artifacts\.py "\$ROLE"/)
  assert.match(receipts.run, /release_artifacts\.py checker/)
  for (const role of ['linux', 'macos', 'windows', 'checker']) {
    assert.equal(build.outputs[role], '${{ steps.receipts.outputs.' + role + ' }}')
    assert.equal(
      desktop.on.workflow_call.outputs[role].value,
      '${{ jobs.build.outputs.' + role + ' }}'
    )
    if (role !== 'checker')
      assert(
        release.stage.steps.some(
          step =>
            step.with?.['artifact-ids'] ===
            '${{ fromJSON(needs.build.outputs.' + role + ").id || 'invalid' }}"
        )
      )
  }
  assert.equal(release.stage.env.BUILDS, '${{ toJSON(needs.build.outputs) }}')
  assert.equal(
    release['verify-main'].steps.at(-2).with['artifact-ids'],
    "${{ fromJSON(needs.stage.outputs.staged).parents.checker.id || 'invalid' }}"
  )
  const setup = build.steps.find(step => step.uses?.startsWith('actions/setup-node@'))
  assert.equal(setup.with['package-manager-cache'], false)
  assert.equal(setup.with.cache, "${{ !inputs.release_sha && 'pnpm' || '' }}")
})

test('release signer integrity pins follow the locked Tauri wrapper and Linux binding', () => {
  const lock = readFileSync(new URL('../pnpm-lock.yaml', import.meta.url), 'utf8')
  const bootstrap = release['sign-main'].steps[0].run
  for (const name of ['cli', 'cli-linux-x64-gnu']) {
    const entry = lock.split("'@tauri-apps/" + name + "@2.13.0':")[1]
    const integrity = entry.match(/integrity: sha512-([\w+/=]+)/)[1]
    assert(
      bootstrap
        .split('fetch("' + name + '",')[1]
        .split('\n')[0]
        .includes(integrity)
    )
  }
  assert.equal((bootstrap.match(/"[a-f0-9]{64}"/g) ?? []).length, 4)
  assert.match(bootstrap, /hashlib\.sha256\(content\)\.hexdigest\(\) != digest/)
  assert.match(bootstrap, /hashlib\.sha512\(data\)\.digest\(\) != base64\.b64decode\(integrity\)/)
})

test('release inline Python runs with a fake signer and synthetic archives only', () => {
  const scripts = release['sign-main'].steps.filter(step => step.run).map(step => step.run)
  assert.deepEqual(
    release['sign-disposable'].steps.filter(step => step.run).map(step => step.run),
    scripts
  )
  const result = spawnSync(
    process.platform === 'win32' ? 'python' : 'python3',
    ['-B', fileURLToPath(new URL('./release_signer_test.py', import.meta.url))],
    {
      input: JSON.stringify(scripts),
      encoding: 'utf8',
    }
  )
  assert.equal(result.status, 0, result.stderr)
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

test(
  'Release waits for the checked main SHA and fails closed on CI and signature errors',
  posix,
  () => {
    const script = release.prepare.steps.find(step => step.name === 'Check the source commit').run
    const fixture = `
    git() { echo "$HEAD_SHA"; }
    gh() {
      case "$*" in
        *verification.verified*) echo "$VERIFIED" ;;
        *commits/main*) echo "$NEW_SHA" ;;
        *linux.yml/runs*)
          if [[ "$*" != *"branch=main"* || "$*" != *"head_sha=$GITHUB_SHA"* ]]; then exit 90; fi
          if [[ "$*" == *"event=push"* ]]; then echo "$PUSH"; else echo "$MANUAL"; fi ;;
        *) exit 91 ;;
      esac
    }
    sleep() { SECONDS=$((SECONDS + 30)); PUSH="$AFTER"; }
    ${script}
  `
    const sha = 'a'.repeat(40)
    const other = 'b'.repeat(40)
    for (const [changes, status] of [
      [{}, 0],
      [{ HEAD_SHA: other }, 1],
      [{ VERIFIED: 'false' }, 1],
      [{ PUSH: 'running', AFTER: 'success' }, 0],
      [{ PUSH: 'running', AFTER: 'success', NEW_SHA: other }, 1],
      [{ PUSH: 'running', AFTER: 'running' }, 1],
      [{ PUSH: 'failure', MANUAL: 'success' }, 0],
      [{ PUSH: 'missing', AFTER: 'missing' }, 1],
      [{ PUSH: 'failure', AFTER: 'failure' }, 1],
    ]) {
      const run = spawnSync('/bin/bash', ['-eo', 'pipefail', '-c', fixture], {
        timeout: 5000,
        env: {
          GITHUB_REPOSITORY: 'example/test',
          GITHUB_SHA: sha,
          HEAD_SHA: sha,
          NEW_SHA: sha,
          VERIFIED: 'true',
          PUSH: 'success',
          MANUAL: 'missing',
          AFTER: 'failure',
          ...changes,
        },
      })
      assert.equal(run.status, status, JSON.stringify(changes))
    }
  }
)
