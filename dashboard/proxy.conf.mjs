// The dev server (`pnpm dashboard:dev`) sends `/api` to the dev API (`pnpm api:dev`) as the
// browser sent it, with the browser's own `Host` and `Origin`, which the API judges
// (`api/src/local_caller`). Before that it sends on only what this machine asked this dev
// server for: to the API every proxied request comes from this machine, whoever sent it.
//
// When the API's answer breaks off before its end (the API was killed), the proxy would keep
// the browser's answer open, and an `EventSource` on `GET /api/events` would wait on a stream
// that is gone; ending the browser's answer too lets it connect again.

/** The dev server's port (`serve.options.port` in `angular.json`), the one the dev API pairs with. */
export const DASHBOARD_PORT = 3200

/** A socket's peer on this machine, as Node writes its address. */
const LOOPBACK_PEERS = ['127.0.0.1', '::1', '::ffff:127.0.0.1']

/** The names this dev server is asked for by. */
const LOOPBACK_NAMES = ['localhost', '127.0.0.1', '[::1]']

/**
 * Why `request` is not sent on, in words for people, or `null` for one that is. It reads the
 * headers as they were sent (`headersDistinct`): `headers` keeps one `Host` of several and joins
 * several `Origin`s into one value.
 */
export function refusalOf(request) {
  const { socket, headersDistinct } = request
  if (!LOOPBACK_PEERS.includes(socket.remoteAddress)) {
    return 'This dev server only sends on requests from this computer'
  }
  const hosts = headersDistinct.host ?? []
  const asked = LOOPBACK_NAMES.map(name => `${name}:${DASHBOARD_PORT}`)
  if (
    socket.localPort !== DASHBOARD_PORT ||
    hosts.length !== 1 ||
    !asked.includes(hosts[0].toLowerCase())
  ) {
    return `This dev server only sends on requests addressed to it as localhost:${DASHBOARD_PORT}`
  }
  // Whether the origin is this dev server's is the API's to say; here only that it is one
  // origin, written as a browser writes it. `URL.parse` answers `null` where `new URL` throws.
  const origins = headersDistinct.origin ?? []
  if (
    origins.length > 1 ||
    (origins.length === 1 && URL.parse(origins[0])?.origin !== origins[0])
  ) {
    return 'This dev server sends on no request whose Origin is not one origin'
  }
  return null
}

export default {
  '/api': {
    // The API's listener by its address (`listener` in `api/src/lib.rs`), not by name:
    // `localhost` can resolve to `::1` first, where the API does not listen and another
    // program may.
    target: 'http://127.0.0.1:3001',
    secure: false,
    logLevel: 'info',
    // Vite sends a request on unless `bypass` answers a path, and then stops only if the
    // response has ended: the refusal is answered here, as the API's own (`BackendError`).
    bypass: (request, response) => {
      const refusal = refusalOf(request)
      if (refusal === null) return undefined
      response.writeHead(403, { 'Content-Type': 'application/json' })
      response.end(JSON.stringify({ kind: 'forbidden', error: refusal }))
      return request.url
    },
    configure: proxy => {
      proxy.on('proxyRes', (upstream, _request, downstream) => {
        upstream.on('close', () => {
          if (!upstream.complete) downstream.destroy()
        })
      })
    },
  },
}
