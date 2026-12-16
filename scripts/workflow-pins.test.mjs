import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { test } from 'node:test'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { isAlias, isMap, isScalar, LineCounter, parseDocument, visit, YAMLParseError } from 'yaml'

function checkWorkflows(files) {
  const pins = new Map()
  for (const [file, source] of files) {
    const lineCounter = new LineCounter()
    const doc = parseDocument(source, { lineCounter })
    for (const error of [...doc.errors, ...doc.warnings]) {
      throw new Error(`${file}: ${error.message}`, { cause: error })
    }
    const resolve = node => (isAlias(node) ? node.resolve(doc) : node)
    const jobs = resolve(doc.get('jobs', true))
    assert(isMap(jobs) && jobs.items.length, `${file}: expected workflow jobs`)

    // Visit anchor definitions once. Expanding every alias would multiply nested collections.
    visit(doc, {
      Alias(_, alias, path) {
        const target = resolve(alias)
        assert(target && !path.includes(target), `${file}: unresolved or recursive alias`)
      },
      Pair(_, { key, value }) {
        const field = resolve(key)
        assert(isScalar(field) && field.value !== '<<', `${file}: unsupported YAML key`)
        if (String(field.value).toLowerCase() !== 'uses') return

        const where = `${file}:${lineCounter.linePos(key.range[0]).line}`
        const action = resolve(value)
        assert(
          isScalar(action) && typeof action.value === 'string',
          `${where}: expected a uses string`
        )
        const ref = action.value
        if (ref === './') return
        const local = ref.startsWith('./')
        const [path, revision, ...extra] = (local ? ref.slice(2) : ref).split('@')
        const segments = path.split('/')
        assert(
          segments.every(part => /^[\w.-]+$/.test(part) && part !== '.' && part !== '..'),
          `${where}: unsupported action path`
        )
        if (local) {
          assert.equal(revision, undefined, `${where}: local actions must be relative paths`)
          return
        }

        assert(
          segments.length >= 2 && !extra.length && /^[a-f0-9]{40}$/i.test(revision ?? ''),
          `${where}: pin the remote action to a full commit`
        )
        const [start, end, nodeEnd] = value.range
        const suffix = source.slice(end, nodeEnd).split('\n', 1)[0]
        assert(
          !source.slice(start, end).includes('\n') &&
            /^[ \t]+# v\d+\.\d+\.\d+[ \t]*\r?$/.test(suffix),
          `${where}: add a same-line release comment (# vX.Y.Z)`
        )
        const repository = segments.slice(0, 2).join('/').toLowerCase()
        const previous = pins.get(repository)
        if (previous) {
          assert.equal(
            revision.toLowerCase(),
            previous.commit,
            `${where}: ${repository} differs from ${previous.where}`
          )
        } else {
          pins.set(repository, { commit: revision.toLowerCase(), where })
        }
      },
    })
  }
  assert(pins.size > 0, 'No remote actions checked')
}

test('every remote workflow action is pinned consistently to a documented release', () => {
  const directory = fileURLToPath(new URL('../.github/workflows/', import.meta.url))
  const files = readdirSync(directory)
    .filter(name => /\.ya?ml$/i.test(name))
    .map(name => [name, readFileSync(join(directory, name), 'utf8')])
  checkWorkflows(files)
})

const commit = 'a'.repeat(40)
const pinned = `org/action@${commit} # v1.2.3`
const workflow = step => `jobs:\n  check:\n    steps:\n      - ${step}\n`
const valid = ['first.yml', workflow(`uses: ${pinned}`)]

test('local workflows, quoted actions, subpaths and anchored steps are supported', () => {
  checkWorkflows([
    valid,
    [
      'second.yaml',
      `jobs:
  local:
    uses: ./.github/workflows/local.yml
  remote:
    uses: org/reusable/.github/workflows/test.yml@${commit} # v1.0.0
  check:
    steps:
      - &setup
        'uses': "org/action/setup@${commit}" # v1.2.3
      - *setup
      - uses: ./
      - uses: ./.github/actions/local
      - run: 'echo "uses: org/action@main"'
`,
    ],
  ])
})

for (const ref of [
  'org/action@main # v1.2.3',
  'org/action@v1',
  'org/action@${{ github.sha }} # v1.2.3',
  'org/action@abcd123 # v1.2.3',
  `org/action@${'z'.repeat(40)} # v1.2.3`,
  `org/action@${commit}`,
  `org/action@${commit} # v1`,
  `org/action@${commit}\n        # v1.2.3`,
  `org/action@${commit}@main # v1.2.3`,
  './local@main',
  './../outside',
  'docker://alpine:latest',
  'null',
]) {
  test(`reject unsupported or undocumented uses value ${JSON.stringify(ref)}`, () => {
    assert.throws(
      () => checkWorkflows([valid, ['bad.yaml', workflow(`uses: ${ref}`)]]),
      assert.AssertionError
    )
  })
}

test('aliases, flow mappings and reusable workflows cannot hide floating actions', () => {
  for (const source of [
    `name: &action org/action@main\n${workflow('uses: *action # v1.2.3')}`,
    workflow('{ "uses": org/action@main }'),
    'jobs:\n  build:\n    uses: org/repo/.github/workflows/build.yml@main',
    workflow('uses: *missing'),
    workflow('&loop { nested: *loop }'),
  ]) {
    assert.throws(() => checkWorkflows([valid, ['bad.yml', source]]), assert.AssertionError)
  }
})

test('different commits of the same host repository fail across files', () => {
  const different = workflow(`uses: Org/Action@${'b'.repeat(40)} # v1.2.4`)
  assert.throws(() => checkWorkflows([valid, ['other.yaml', different]]), assert.AssertionError)
})

test('empty coverage, malformed YAML and duplicate keys fail closed', () => {
  assert.throws(() => checkWorkflows([]), assert.AssertionError)
  assert.throws(
    () => checkWorkflows([['local.yml', workflow('uses: ./local')]]),
    assert.AssertionError
  )
  for (const source of ['jobs: [', workflow(`uses: ${pinned}\n        uses: ${pinned}`)]) {
    assert.throws(
      () => checkWorkflows([valid, ['bad.yml', source]]),
      error => error.cause instanceof YAMLParseError
    )
  }
})
