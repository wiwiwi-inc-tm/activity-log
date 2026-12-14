// The dashboard dev server's proxy (`dashboard/proxy.conf.mjs`). It sends on only what this
// machine asked this dev server for, answering anything else as the API refuses (403,
// `forbidden`); and when the API's answer breaks off (the API was killed), the browser's answer
// ends too, so an open `EventSource` sees its stream end and connects again. Run with
// `node --test scripts/`.
import assert from 'node:assert/strict'
import { EventEmitter } from 'node:events'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import config, { DASHBOARD_PORT } from '../dashboard/proxy.conf.mjs'

const api = config['/api']

/** A file of the repository, read from its root. */
function repositoryFile(path) {
  return readFileSync(new URL(`../${path}`, import.meta.url), 'utf8')
}

/** The proxy's view of one proxied request: the API's answer and the browser's. */
function proxied() {
  const proxy = new EventEmitter()
  api.configure(proxy, api)
  const upstream = Object.assign(new EventEmitter(), { complete: false })
  const downstream = {
    destroyed: 0,
    destroy() {
      this.destroyed++
    },
  }
  proxy.emit('proxyRes', upstream, {}, downstream)
  return { upstream, downstream }
}

/** A request as Node hands it to the proxy: its socket and its headers as they were sent. */
function asked({ peer = '127.0.0.1', port = DASHBOARD_PORT, host = ['localhost:3200'], origin }) {
  return {
    url: '/api/providers',
    socket: { remoteAddress: peer, localPort: port },
    headersDistinct: { host, ...(origin === undefined ? {} : { origin }) },
  }
}

/** What `bypass` did with `request`: what it returned and what it answered, if anything. */
function bypassed(request) {
  const answer = { status: undefined, headers: undefined, body: undefined, writableEnded: false }
  const response = {
    get writableEnded() {
      return answer.writableEnded
    },
    writeHead(status, headers) {
      answer.status = status
      answer.headers = headers
    },
    end(body) {
      answer.body = body
      answer.writableEnded = true
    },
  }
  const returned = api.bypass(request, response, api)
  return { returned, answer }
}

/** Checks the request went on to the API untouched: nothing answered, nothing returned. */
function assertSentOn(request, about) {
  const { returned, answer } = bypassed(request)
  assert.equal(returned, undefined, about)
  assert.equal(answer.writableEnded, false, about)
  assert.equal(answer.status, undefined, about)
}

/**
 * Checks the request was answered here as the API refuses, in the way that makes Vite stop:
 * a path returned and the response ended (anything else and Vite sends the request on).
 */
function assertRefused(request, about) {
  const { returned, answer } = bypassed(request)
  assert.equal(answer.status, 403, about)
  assert.equal(answer.headers['Content-Type'], 'application/json', about)
  const body = JSON.parse(answer.body)
  assert.equal(body.kind, 'forbidden', about)
  assert.equal(typeof body.error, 'string', about)
  assert.equal(answer.writableEnded, true, about)
  assert.equal(typeof returned, 'string', about)
}

test('an answer of the API that breaks off ends the browser’s answer', () => {
  const { upstream, downstream } = proxied()

  upstream.emit('close')

  assert.equal(downstream.destroyed, 1)
})

test('an answer of the API that ends as it should is left to end by itself', () => {
  const { upstream, downstream } = proxied()

  upstream.complete = true
  upstream.emit('close')

  assert.equal(downstream.destroyed, 0)
})

test('the proxy sends /api to the address the dev API listens on, never to a name', () => {
  const target = new URL(api.target)

  // `localhost` may resolve to `::1` first, where the API does not listen.
  assert.equal(target.protocol, 'http:')
  assert.equal(target.hostname, '127.0.0.1')
  assert.equal(target.pathname, '/')
  const { scripts } = JSON.parse(repositoryFile('package.json'))
  assert.match(scripts['api:dev'], new RegExp(`\\bPORT=${target.port}\\b`))
})

test('the proxy still sends /api to the dev API, as the browser sent it', () => {
  assert.equal(api.target, 'http://127.0.0.1:3001')
  // The API judges the browser's own `Host` and `Origin`, and takes no forwarding header.
  assert.equal(api.changeOrigin, undefined)
  assert.equal(api.xfwd, undefined)
  assert.equal(api.headers, undefined)
})

test('a request this machine sent to this dev server goes on', () => {
  for (const host of ['localhost:3200', 'LOCALHOST:3200', '127.0.0.1:3200', '[::1]:3200']) {
    assertSentOn(asked({ host: [host] }), host)
  }
  for (const peer of ['127.0.0.1', '::1', '::ffff:127.0.0.1']) {
    assertSentOn(asked({ peer }), peer)
  }
  assertSentOn(asked({ origin: ['http://localhost:3200'] }), 'its own page')
  // One origin as a browser writes it: whether it is this dev server's, the API says.
  assertSentOn(asked({ origin: ['http://evil.example'] }), 'another page')
})

test('a request from another machine is refused, whatever it says', () => {
  for (const peer of ['192.0.2.7', '::ffff:192.0.2.7', '2001:db8::7', '0.0.0.0']) {
    assertRefused(asked({ peer }), peer)
  }
  // A socket that is gone has no peer.
  const gone = { ...asked({}), socket: { remoteAddress: undefined, localPort: DASHBOARD_PORT } }
  assertRefused(gone, 'no peer')
})

test('a request for another name or port is refused', () => {
  for (const host of [
    [],
    ['localhost'],
    ['localhost:3001'],
    ['localhost:'],
    ['localhost:03200'],
    ['user@localhost:3200'],
    ['localhost.:3200'],
    ['localhost.evil.example:3200'],
    ['evil.example:3200'],
    ['192.0.2.7:3200'],
    [' localhost:3200'],
    ['localhost:3200', 'localhost:3200'],
    ['localhost:3200', 'evil.example:3200'],
    // Node hands on a value that is no UTF-8 as Latin-1 text: a second `Host` stays a second
    // one here, where Rocket would drop it unseen.
    ['localhost:3200', '\u00ff'],
    ['\u00ff', 'localhost:3200'],
  ]) {
    assertRefused(asked({ host }), JSON.stringify(host))
  }
  // The dev server on another port (an ambient `PORT` moves it) is not the one the API pairs with.
  assertRefused(asked({ port: 4200, host: ['localhost:4200'] }), 'another port')
  assertRefused(asked({ port: 4200 }), 'another port, asked as this one')
})

test('an Origin that is not one origin is refused here, typed, without a throw', () => {
  for (const origin of [
    ['null'],
    [''],
    ['http://'],
    ['not a url'],
    ['http://localhost:3200/'],
    ['http://localhost:3200?'],
    ['HTTP://localhost:3200'],
    ['http://LOCALHOST:3200'],
    ['http://user@localhost:3200'],
    ['http://localhost:80'],
    ['http://löcalhost:3200'],
    ['http://localhost:3200ÿ'],
    ['http://localhost:3200', 'http://localhost:3200'],
    ['http://localhost:3200', 'http://evil.example'],
    // An `Origin` that is no UTF-8, alone or beside this dev server's own: Rocket would not
    // see it, so it is refused before it is sent on.
    ['\u00ff'],
    ['http://localhost:3200', '\u00ff'],
  ]) {
    assertRefused(asked({ origin }), JSON.stringify(origin))
  }
})

test('the dev server’s port is one fact: Angular’s, Tauri’s and the proxy’s', () => {
  const angular = JSON.parse(repositoryFile('dashboard/angular.json'))
  const serve = angular.projects.dashboard.architect.serve
  assert.equal(serve.options.port, DASHBOARD_PORT)
  assert.equal(serve.options.proxyConfig, 'proxy.conf.mjs')

  const tauri = JSON.parse(repositoryFile('desktop/tauri.conf.json'))
  assert.equal(new URL(tauri.build.devUrl).port, String(DASHBOARD_PORT))

  // The browser's dev server keeps Angular's own host, this machine.
  const { scripts } = JSON.parse(repositoryFile('dashboard/package.json'))
  for (const name of ['start', 'dev']) {
    assert.doesNotMatch(scripts[name], /--host|--port/, name)
  }
})

test('the proxy refuses with a kind the backend has', () => {
  const generated = repositoryFile('dashboard/src/app/generated/activity.ts')
  const kinds = /export const BACKEND_ERROR_KINDS = (\[[^\]]*\])/.exec(generated)

  assert.ok(JSON.parse(kinds[1]).includes('forbidden'))
})
