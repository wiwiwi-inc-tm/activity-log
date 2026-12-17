import { posix as path } from 'node:path'
import { parsers as html } from 'prettier/plugins/html'
import { parsers as markdown } from 'prettier/plugins/markdown'

function headingText(node) {
  if (node.type === 'text' || node.type === 'inlineCode') return node.value
  return node.children?.map(headingText).join('') ?? ''
}

// GitHub keeps spaces as individual hyphens and numbers collisions in document order.
function addHeading(anchors, heading) {
  const base = heading
    .toLowerCase()
    .replace(/[^\p{L}\p{M}\p{N}\p{Pc} -]/gu, '')
    .replaceAll(' ', '-')
  let id = base
  for (let i = 1; anchors.has(id); i++) id = `${base}-${i}`
  anchors.add(id)
}

// Keep the Prettier syntax-tree details here. A table containing Markdown lists spans
// several HTML nodes, so parse the raw HTML together, keeping the original line numbers.
function document(source, checkCommand) {
  const anchors = new Set()
  const links = []
  const raw = []
  function visit(node) {
    const line = node.position.start.line
    switch (node.type) {
      case 'heading':
        addHeading(anchors, headingText(node))
        break
      case 'image':
      case 'link':
      case 'definition':
        links.push({ line, url: node.url })
        break
      case 'html':
        for (const [i, part] of node.value.split('\n').entries()) {
          raw[line - 1 + i] = (raw[line - 1 + i] ?? '') + part
        }
        break
      case 'inlineCode':
        checkCommand(node.value, line)
        break
      case 'code':
        if (['bash', 'sh', 'shell', 'console', 'zsh'].includes(node.lang)) {
          node.value.split('\n').forEach((text, i) => checkCommand(text, line + i + 1))
        }
        break
    }
    node.children?.forEach(visit)
  }
  visit(markdown.markdown.parse(source, {}))
  if (raw.length) {
    html.html.parse(raw.join('\n'), { parser: 'html' }).walk(node => {
      for (const attr of node.attrs ?? []) {
        if (attr.name === 'id' || (node.name === 'a' && attr.name === 'name'))
          anchors.add(attr.value)
        if (attr.name === 'href' || attr.name === 'src') {
          links.push({ line: attr.sourceSpan.start.line + 1, url: attr.value })
        }
      }
    })
  }
  return { anchors, links }
}

// Only script invocations in authored examples. Never run a snippet or infer installed tools.
function checkScripts(text, packages, fail) {
  const example = text.replace(/(^|\s)#.*$/, '')
  for (const match of example.matchAll(/(?:^|\s)pnpm\s+([^;&|]+)/g)) {
    const words = match[1].trim().split(/\s+/)
    let dir = '.'
    let run = false
    while (words[0]?.startsWith('-') || (!run && words[0] === 'run')) {
      const flag = words.shift()
      if (flag === 'run') run = true
      else if (flag === '--dir' || flag === '-C') dir = words.shift()
      else if (flag.startsWith('--dir=')) dir = flag.slice(6)
    }
    if (!run && (words[0] === 'exec' || words[0] === 'install')) continue
    const name = words[0]
    const manifest = path.join(dir || '.', 'package.json')
    if (!name || !Object.hasOwn(packages.get(manifest) ?? {}, name)) {
      fail(`unknown pnpm script ${name ?? '(missing)'} in ${manifest}`)
    }
  }
}

function brokenLink(file, url, targets, documents) {
  if (/^(?:[a-z][a-z\d+.-]*:|\/\/)/i.test(url)) return false
  const [address, fragment] = url.split(/#(.*)/s)
  let target, anchor
  try {
    target = decodeURIComponent(address.split('?')[0])
    anchor = decodeURIComponent(fragment ?? '')
  } catch {
    return true
  }
  const resolved = target ? path.join(path.dirname(file), target) : file
  const name = resolved.replace(/\/$/, '') || '.'
  if (target.startsWith('/') || !targets.has(name)) return true
  return anchor !== '' && !documents.get(name)?.anchors.has(anchor)
}

export function checkDocs(files, read) {
  const documents = new Map()
  const packages = new Map()
  const targets = new Set(files)
  const errors = []
  for (const file of files) {
    for (let dir = path.dirname(file); !targets.has(dir); dir = path.dirname(dir)) {
      targets.add(dir)
    }
    if (path.basename(file) === 'package.json') packages.set(file, JSON.parse(read(file)).scripts)
  }
  for (const file of files) {
    if (!file.endsWith('.md') || path.basename(file) === 'CLAUDE.md') continue
    const guide =
      !/^docs\/(?:adr|plans|mockups)\//.test(file) &&
      (/(^|\/)(README|AGENTS|RELEASING|SECURITY|CONTRIBUTING)\.md$/.test(file) ||
        file === 'docs/testing-windows-on-mac.md')
    try {
      const page = document(read(file), (text, line) => {
        if (!guide) return
        checkScripts(text, packages, message => errors.push(`${file}:${line}: ${message}`))
      })
      documents.set(file, page)
    } catch (cause) {
      throw new Error(`Cannot check ${file}`, { cause })
    }
  }
  for (const [file, { links }] of documents) {
    for (const { line, url } of links) {
      if (brokenLink(file, url, targets, documents))
        errors.push(`${file}:${line}: broken link ${url}`)
    }
  }
  return errors
}
