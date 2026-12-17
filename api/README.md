# Local HTTP API

The [Rocket server](src/lib.rs) runs the shared [collection host](../core/README.md#backend).
It listens on localhost without authentication. Anyone with access can read activity and
diagnostics, trigger collection and clear logs. Keep it on a trusted machine.
See the [security policy](../SECURITY.md#intended-behaviour).

## Start the server

After [setup](../CONTRIBUTING.md#setup), run `pnpm api:start` from the repository root for the
[dev profile](../CONTRIBUTING.md#dev-profile). For the installed profile, use

```bash
cargo run --release -p api
```

The default port is `3000`. [The launcher](src/main.rs) reads `PORT` and takes one optional
argument, `--config <path>`, after Cargo's `--` (for example `cargo run --release -p api -- --config /srv/demo/config.toml`). A missing file means no sources. A read or
parse error at startup stops the server. Configure connections with the [CLI](../cli/README.md)
or desktop app. The API watches for edits and starts collecting the last 30 days on launch.
The API does not serve Angular assets.

For the [web dashboard](../dashboard/README.md), `pnpm dev` runs both servers, with the API
on port `3001` and Angular on `3200`. The development proxy forwards `/api` including the event stream.

## Routes

Send POST bodies as `application/json`. Ranges are RFC 3339 instants, inclusive at the start and
exclusive at the end, up to 10 years.

| Method & Route                  | Description                                                                                                                       |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `GET /api/events`               | Server-sent events (`text/event-stream`) pushing live host state; see below                                                       |
| `GET /api/runtime-state`        | Coherent `RuntimeState` pair (`activity` + `providers` with stamps); `activity.state.kind` is `empty` before the first collection |
| `GET /api/activity`             | Last collection log: `202` partial log (`meta.pending`), `200` finished log or `CollectionFailedResponse`, `503` if none yet      |
| `GET /api/providers`            | Per-connection startup status, typed `problem`, `recheckable`, and `degraded` state after a failed collection                     |
| `POST /api/collect`             | Body `{ "start", "end" }` with optional `"mode"`. Starts or joins a run and returns `202`/`200` `CollectAnswer`                   |
| `POST /api/connections/recheck` | Body `{ "source", "name" }`. Re-runs startup check and re-collects that kind; answers `200` `RecheckAnswer` (`404` if unknown)    |
| `POST /api/export`              | Body `{ "format", "start", "end", "timeZone", "entries" }` (up to 64 MiB). Returns `{ "fileName", "content" }`                    |
| `GET /api/logs`                 | In-memory diagnostic log entries                                                                                                  |
| `DELETE /api/logs`              | Clear in-memory diagnostic logs (`204`)                                                                                           |

`POST /api/collect` accepts an optional `"mode": "force"` to refresh the requested days. The default is `"normal"`, which joins an ordinary run already collecting that range. A forced request replaces an ordinary run of the same range.

Both modes join a refresh already running for that range. A different range replaces the current run. If a reply is lost, check `GET /api/runtime-state` before requesting another collection.

A running log can still show earlier entries for pending connections. Check the provider
status for failures even after collection ends. A failed collection returned by `GET /api/activity`
describes the last run and still has HTTP status 200.

## Examples

To collect one local day in Berlin, send this body to `POST /api/collect`.

```json
{ "start": "2026-03-01T23:00:00Z", "end": "2026-03-02T23:00:00Z" }
```

To export an empty selection for that day, send the following to `POST /api/export`. This
renders the entries in the request, independent of the current collection. Supply an IANA zone.

```json
{
  "format": "markdown",
  "start": "2026-03-01T23:00:00Z",
  "end": "2026-03-02T23:00:00Z",
  "timeZone": "Europe/Berlin",
  "entries": []
}
```

The response is HTTP 200 with this JSON body.

```json
{
  "fileName": "activity-2026-03-02-2026-03-02.md",
  "content": "# Activity Summary — 2026-03-02 00:00 to 2026-03-03 00:00\n\nTotal: 0 events\n\n"
}
```

## Live event stream

Open `GET /api/events` on the standalone server with

```bash
curl -N http://localhost:3000/api/events
```

- **Events:** Each named event carries one line of compact JSON.
  - `state`: full `RuntimeState` pair (`activity` + `providers`), sent first on connect, then when authority changes after a config install or a replacement of the account behind a connection.
  - `activity`: `{ "epoch", "authority", "revision", "state" }` as collection snapshots arrive or finish.
  - `providers`: `{ "epoch", "authority", "revision", "providers" }` as startup checks or collection failures update a source.
  - `ping`: `{ "epoch" }` sent every 15 seconds while idle.
- **Ordering stamps:** `epoch` identifies the server process, `authority` identifies the current configuration and account boundary, and `revision` comes from one host-wide counter shared by both parts: each part carries the revision at which it last changed. A slow reader skips intermediate updates, never the latest state of either part.

On reconnect, take the new `state` as the baseline. There are no event IDs and no replay.
Keep both parts together across a change of epoch or authority. Within that pair, compare
each part's revision with the last one applied for that part. See the [push contract, §5](../docs/plans/shared-contracts.md#5-push-contract-r-p1-user-decision-4-core-in-step-5-the-coherent-read-in-step-6-the-stream-in-step-6a).

## Provider health

Provider health uses `scopeMissing` when the remote server confirms that the token lacks a scope. A busy answer still uses `throttled`. An optional `fixAction` uses the web action shape on this API. Native targets are available only in the macOS desktop app.

An unavailable Calendar feed can include a `feedHelp` action with instructions and public links to calendar settings. The `feedUnavailable` problem covers HTTP 401, 403 and 404 when the host is not busy. The reason retains the HTTP status and the original host.

## Error responses

Handle errors by `kind`. Every API error returns `{ "kind", "error" }`, where `error` is human-readable and `kind` is one of the typed `BackendErrorKind` values (`noData`, `invalidRequest`, `notFound`, `alreadyExists`, `busy`, `conflict`, `noLocation`, `unprotectable`, `badConfig`, `tooLarge`, `secretStoreUnavailable`, `secretStoreRefused`, `internal`).
