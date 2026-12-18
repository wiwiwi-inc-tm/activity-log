# AGENTS.md

Apply these rules to every change. Report each violation in review.

## Where things are

- `core/`: shared Rust library: models, collectors, providers, cache, runtime, settings, secrets, export, TypeScript generation
- `api/`: Rocket HTTP API ([api/README.md](api/README.md))
- `cli/`: the CLI and the `generate-ts` binary ([cli/README.md](cli/README.md))
- `dashboard/`: Angular app on generated DTOs
- `desktop/`: Tauri shell around the dashboard

Before editing a folder, read its rules.

- [core/AGENTS.md](core/AGENTS.md): remote APIs, secrets, files, settings, cache
- [desktop/AGENTS.md](desktop/AGENTS.md): capabilities, updater, local fixes, installer, plugins
- [dashboard/AGENTS.md](dashboard/AGENTS.md): Angular, UI, accessibility

Domain words: [CONTEXT.md](CONTEXT.md). Decisions: [docs/adr/](docs/adr/). The push contract: [docs/plans/shared-contracts.md](docs/plans/shared-contracts.md) §5. Module docs (`//!`) explain their module.

## Code quality

- Branch on enums, unions, error kinds or status codes. Never parse display text to make decisions.
- Make wrong states unrepresentable: one union of states, not flags or nullable fields that must agree; an `Option` or a variant, never a sentinel (`""`, `-1`, `"unknown"`, a marker string). What a source lacks is absent
- One source of truth per fact: contracts are generated from Rust, a rule lives in one place, values are derived. Delete what a change replaces
- Types hold across every boundary (HTTP, IPC, events, cache, generated DTOs): no `any`, no casts where narrowing works, no error strings a caller must tell apart. Check untrusted input where it enters
- Errors keep their kind and cause: never swallow one, never merge different failures
- Tests fail without the fix they guard and assert kinds and results, not wording, unless the wording is the product (redaction, agreed texts)

## Rust

- Shared domain and API types live in `core/src/model/<domain>/`, one struct per file. `api` and `cli` use `core` for shared logic
- A module with tests is `foo/mod.rs` plus `foo/tests.rs`; never `foo.rs` beside `foo/tests.rs`
- Keep public wire fields compatible unless the task changes the contract
- Failures a caller tells apart are enums or kinds, never `Result<_, String>`. Every error crossing the backend boundary is a `BackendError`, its kind mapped only in `core/src/backend_error/`
- Instants only: requests carry a `[start, end)` range of RFC 3339 instants; entries carry RFC 3339 timestamps. `core` and `api` never read the machine's time zone. Clients turn local days into instants (the dashboard in the browser's zone, the CLI in the terminal's). `core` groups by local day only in an IANA zone the request carries (`ExportRequest.timeZone`)
- Two exceptions, converted where parsed: macOS `last`, and ICS times without a zone, which `collect/calendar` reads with `local_zone()`. Both are wall-clock input without an offset
- A subprocess whose output is parsed runs through `platform::parsed_output_command` (`LC_ALL=C`). The WSL script exports it itself
- Log through `diagnostics::info/warn/error`, never `eprintln!`
- OS-specific code: the parent gates platform-named children (`windows`, `macos`, `linux`; one may serve several targets) with `#[cfg(target_os)]` and picks one with an `imp` alias. It adds one `fallback` only for targets its children leave out, answering as an unsupported system (a connection checks as `unsupported`). Only the parent's functions call `imp::…`. An item one OS alone has may be re-exported at the parent for callers gated on that OS, without a fallback. Never a `foo_impl` no-op twin. `platform` is a library of OS APIs that only code gated on the same OS calls. Shared logic stays shared
- Comments only where behaviour is not obvious. Keep PowerShell and subprocess integrations at parity unless the task replaces them

## Security

- Never log, print or return a secret, token, configured feed URL or user info. A server's error text reaches people only through `remote_error`'s sanitizer ([core/AGENTS.md](core/AGENTS.md))
- Environment variables never configure a source. Treat `.env` as data and never load it into the process environment.
- Tests must never access the user's secret store. Only the dedicated real-store tests may use an isolated test item under the conditions in `core/AGENTS.md`
- Webview permissions, update trust and local actions follow [desktop/AGENTS.md](desktop/AGENTS.md)

## API

- `POST /api/collect`: accepts an optional `CollectRequest.mode` (`normal` by default). Only `force` bypasses day freshness for the requested range. It respects provider waits, offline cache reads and Figma discovery limits. Keep mode out of `CollectOptions` and cache identity. The route answers `202` with the running snapshot. Each `CollectAnswer` includes the log or failure, the host's `kind` (`ShownActivity` of `running`, `ready` or `failed`) and the `stamp` (`PartStamp`) of the installed or displayed activity.

## Dashboard boundary

- No business logic in the dashboard: provider data, domain rules and derived results come from Rust DTOs. Aggregating what is shown (meeting time per local day, counts, grouping) is presentation
- Never declare a backend shape by hand anywhere in `dashboard/`. `types:check` only catches drift in the generated files

## Generated files

- Run `pnpm types:generate` and commit its output after changing anything the generator reads: DTO types, `core/src/ts/` constants (`COLLECT_MAX_DAYS`, `BACKEND_ERROR_KINDS`, `SOURCES`), command and event names in `core/src/ipc/` and `core/src/menu/`, and `RuntimeMessage::EVENTS`. `pnpm types:check` compares only `dashboard/src/app/generated/activity.ts` and `index.ts`. Never hand-merge generated output
- Run `pnpm cli:reference:generate` and commit `cli/reference.md` after changing public CLI help
- `desktop/gen/` is Tauri output: never hand-edit it, and keep it ignored
- A file a check compares byte for byte is pinned `eol=lf` in `.gitattributes`. Add each new one there

## Scripts, verification, CI

- Use namespaced root scripts (`api:`, `cli:`, `core:`, `desktop:`, `dashboard:`, `release:`, `types:`, `verify`), never vague `start`, `build` or `collect`
- Run `pnpm verify` before calling a change done. If you cannot, say so in the handoff. Groups and setup: [CONTRIBUTING.md#verification](CONTRIBUTING.md#verification)
- Run `gh workflow run windows.yml --ref <branch>` before finishing changes to Windows-gated code, file and path handling, the desktop crate or the secret store. Run `macos.yml` for macOS or Keychain changes. `pnpm win:check` in `nix develop .#windows` compile-checks Windows locally
- Pin every remote workflow action to a full commit with a same-line `# vX.Y.Z` comment, one commit per repository (`pnpm workflows:check`, which runs this and further workflow checks; see [CONTRIBUTING.md#verification](CONTRIBUTING.md#verification)). Checkout, Node, pnpm and artifact actions run on Node 24. Release artifact downloads fail on a digest mismatch. Rustup and both Nix shells read `rust-toolchain.toml`; keep the Windows cross target
- Linux CI runs preflight and then the three groups in separate checkouts on every pull request, push to main and manual dispatch. The required `check` job must cover every other job, including the backend's isolated Secret Service checks. The backend job fails if the Linux ACL test runs as root or skips its assertions. Superseded PR runs are cancelled.
- `Cargo.toml` owns the version. Only the Release workflow creates release tags. The release procedure is in [RELEASING.md#releases](RELEASING.md#releases)

## Release artifacts

- Require all three builds and both native checks on the prepared commit before signing. Keep artifact IDs, digests and producer attempts together across reruns (`scripts/release_artifacts.py`).
- Keep signers free of project code, checkout and token permissions. Verify the pinned Tauri CLI packages. Sign five updates with `--app-version`, excluding the DMG. Only `sign-main` uses the `release` environment, even on dry runs. Other branches require `dry_run` and use `sign-disposable`.
- Assemble the six bundles and `latest.json` without keys. Verify those exact bytes on a separate runner with `check-update-files`. Never use checker output to select the candidate.
- Only `publish` may request write access. Recheck the candidate and reviewed main SHA, push only a new leased tag and compare remote assets before and after publication (`scripts/release_publish.py`). Follow [release recovery](RELEASING.md#build-and-publish) for interrupted uploads.

## Changes and docs

- Do not reintroduce the old TypeScript backend or thin compatibility files. Delete obsolete files
- Update the doc that owns what you changed: this file, a scoped `AGENTS.md`, a module doc or a README
- New plans and design notes go only in the ignored `.agent-notes/`. Never relocate, delete or rewrite files under `docs/plans/`; code references `shared-contracts.md` §5
