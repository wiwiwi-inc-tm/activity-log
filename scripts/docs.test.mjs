import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { checkDocs } from './docs.mjs'

test('tracked documentation links and pnpm scripts resolve', () => {
  const cwd = fileURLToPath(new URL('../', import.meta.url))
  // Match the index's spelling even on case-insensitive systems. Unstaged deletions count.
  const files = execFileSync('git', ['ls-files', '-z'], { cwd, encoding: 'utf8' })
    .split('\0')
    .filter(file => file && existsSync(join(cwd, file)))
  const errors = checkDocs(files, file => readFileSync(join(cwd, file), 'utf8'))
  assert.equal(errors.length, 0, errors.join('\n'))
})

function check(fixture) {
  return checkDocs(Object.keys(fixture), file => fixture[file])
}

test('Markdown and HTML links resolve across tables, headings and directory boundaries', () => {
  assert.deepEqual(
    check({
      'README.md': [
        '[Guide](guide/) and [commands][ref]',
        '',
        '[ref]: guide/README.md#run-pnpm-dev-1',
        '',
        '<a href="guide/README.md#run-pnpm-dev">Guide</a>',
        '',
        '<table><tr><td>',
        '',
        '- ![icon](pics/icon%20one.svg)',
        '',
        '</td><td><img alt="icon" src="pics/icon%20one.svg"></td></tr></table>',
      ].join('\n'),
      'guide/README.md': [
        '## Run `pnpm dev`!',
        '',
        '## Run **pnpm dev**',
        '',
        '| Section |',
        '| --- |',
        '| [Top](../README.md) |',
        '',
        '<a id="example"></a>',
        '',
        '[Example](#example)',
        '',
        '```markdown',
        '[example](missing.md)',
        '```',
      ].join('\n'),
      'package.json': '{"scripts":{"dev":"unused"}}',
      'test.md':
        '[Encoded](guide/README.md#run-pnpm-dev%2D1) and [external](https://example.org/#ignored)',
      'pics/icon one.svg': '',
    }),
    []
  )
})

test('missing files, escaped paths, case, malformed escapes and absent anchors fail at their source', () => {
  const bad = ['missing.md', '../outside', 'Guide.md', 'bad%xx', 'guide.md#sample', '#absent']
  assert.deepEqual(
    check({
      'README.md':
        bad.map(url => `[bad](${url})`).join('\n') + '\n\n<p>\n<img src="gone.svg">\n</p>',
      'guide.md': '```markdown\n## Sample\n```',
    }),
    [
      ...bad.map((url, i) => `README.md:${i + 1}: broken link ${url}`),
      'README.md:9: broken link gone.svg',
    ]
  )
})

test('historical commands stay historical, but their links and the push heading still count', () => {
  const section =
    '5. Push contract (R-P1, user decision 4; core in step 5, the coherent read in step 6, the stream in step 6a)'
  const anchor =
    '5-push-contract-r-p1-user-decision-4-core-in-step-5-the-coherent-read-in-step-6-the-stream-in-step-6a'
  assert.deepEqual(
    check({
      'AGENTS.md': `[Contract](docs/plans/shared-contracts.md#${anchor})`,
      'docs/plans/shared-contracts.md': `## ${section}\n\n` + '`pnpm retired`',
      'docs/adr/example.md': '`pnpm retired` and [link](gone.md)',
      'docs/plans/2.0/README.md': '`pnpm retired` and [contract](../shared-contracts.md)',
    }),
    ['docs/adr/example.md:1: broken link gone.md']
  )
})

test('script names are checked in the selected package, including inline and shell examples', () => {
  assert.deepEqual(
    check({
      'package.json': '{"scripts":{"verify":"unused"}}',
      'dashboard/package.json': '{"scripts":{"test:layout":"unused"}}',
      'dashboard/README.md': [
        '`pnpm verify` and `pnpm -s nonexistent`',
        '',
        '```bash',
        'pnpm install',
        'pnpm --dir dashboard exec playwright install',
        'pnpm --dir dashboard run test:layout && pnpm --dir=dashboard test:layout',
        'pnpm run verify && pnpm -C dashboard verify',
        'pnpm test:layout # pnpm ignored',
        '```',
      ].join('\n'),
    }),
    [
      'dashboard/README.md:1: unknown pnpm script nonexistent in package.json',
      'dashboard/README.md:7: unknown pnpm script verify in dashboard/package.json',
      'dashboard/README.md:8: unknown pnpm script test:layout in package.json',
    ]
  )
})
