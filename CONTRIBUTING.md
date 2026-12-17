# Contributing

One maintainer reviews changes. Keep each pull request focused and include test results.

## Before you start

- **Bugs:** open an [issue](https://github.com/wiwiwi-inc-tm/activity-log/issues/new/choose) with the
  steps, or a pull request for a small, obvious fix.
- **Features, new sources, larger refactors:** open an issue first and wait for an answer, so
  nobody spends a weekend on a change that cannot be merged.
- **Security problems:** never in public; see [SECURITY.md](SECURITY.md).

## The rules live in AGENTS.md

[`AGENTS.md`](AGENTS.md) (also `CLAUDE.md`) holds the code rules for people and coding agents
alike: the Rust rules and the code quality bar a review holds every change to. `core/`, `desktop/`
and `dashboard/` each have their own `AGENTS.md`. Read the root and the file for each folder your
change touches. In short:
the backend contract is owned by Rust and generated for the dashboard, cases are told apart by types
and never by text, and a change updates the docs it makes wrong. Domain words are in
[`CONTEXT.md`](CONTEXT.md).

Start with the [requirements](#requirements) and [setup](#setup). Review the [dev profile](#dev-profile)
before adding test connections. Before opening a pull request, run [verification](#verification).

## Requirements

- [Rustup](https://rustup.rs/) 1.28 or newer, or [Nix](https://nixos.org). Both read the pinned compiler, rustfmt and Clippy from [`rust-toolchain.toml`](rust-toolchain.toml).
- [Node.js](https://nodejs.org) `^22.22.3`, `^24.15.0`, or `>= 26`
- [pnpm](https://pnpm.io) `>= 10`
- Windows or macOS for the local Outlook and System sources

Verification also needs Python 3.11 or later and git-cliff. The default `nix develop` shell
provides the toolchain. For a native desktop build, check the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

## Setup

```bash
git clone https://github.com/wiwiwi-inc-tm/activity-log.git
cd activity-log
rustup toolchain install  # or enter the development shell with nix develop
pnpm install
```

Run commands from the repository root. Start the [web dashboard](dashboard/README.md) with
`pnpm dev` or the [desktop app](desktop/README.md) with `pnpm desktop:dev`. For a terminal-only
run see the [CLI guide](cli/README.md).

## Dev profile

The development scripts (`pnpm dev`, `pnpm desktop:dev`, `pnpm api:start`, `pnpm api:dev`, `pnpm cli:collect`) set `ACTIVITY_LOG_PROFILE=dev`, giving debug builds these separate defaults.

| What          | Dev profile                                                                                      | Installed                                         |
| ------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------- |
| Settings      | `activity-log-dev/config.toml` in the OS config directory                                        | `activity-log/config.toml`                        |
| Per-day cache | `activity-log-dev/cache` in the OS cache directory                                               | `activity-log/cache`                              |
| Secrets       | always a key file, `activity-log-dev/secret.key` in the local data directory, never the keychain | [OS keychain or key file](core/README.md#secrets) |

Each process says once which profile it uses (`Using the dev profile: …`), and the desktop's window title ends in `(dev)`. Release builds ignore the variable (and say so), and a debug build accepts only `dev` as a nonempty value. The test scripts do not set it.

**Check overrides first.** `--config` and `ACTIVITY_LOG_CONFIG` still select the settings file.
`ACTIVITY_LOG_CACHE_DIR` and `ACTIVITY_LOG_SECRET_KEY_FILE` can redirect the cache and key file too.
Keep these paths separate from installed data. A plain debug build without the profile uses the
installed defaults. Use `pnpm cli:collect sources add git` to create a development connection.
Secrets sealed with the installed keychain won't open here. Enter any needed test credentials
through the dev profile's own prompts.

## Common tasks

The [project overview](README.md#guides) links each package to its guide. Run `pnpm types:generate`
after changing generator inputs and commit the updated files. `pnpm types:check` compares the checked-in
TypeScript with the Rust contract. See the [generated file rules](AGENTS.md#generated-files) and
[release procedure](RELEASING.md#releases).

Run `pnpm cli:reference:generate` after changing the public CLI help and commit the
[command reference](cli/reference.md). The generator uses the same Clap definitions as the binary.
In the [CLI guide](cli/README.md), put literal `activity-log` commands in `sh` fences, one per line.
Use inline code for examples that need shell quoting, pipes or expansion.

## Verification

[Set up Chromium for the layout tests](#chromium-for-layout-tests). Run the repository verification gate before considering any change complete.

```bash
pnpm verify
```

Run `pnpm verify:docs` to check relative links, heading anchors and pnpm script names,
compare the CLI reference with Clap and parse the CLI guide examples without executing them.
Run `pnpm cli:reference:check` for the CLI checks alone. Neither command rewrites the reference.

Run any group below on its own to narrow down a failure.

| Command                 | Checks                                                                                                              |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `pnpm verify:preflight` | Workflow pins, docs and CLI examples, generated CLI and TypeScript drift, formatting, versions and release tests    |
| `pnpm verify:backend`   | Workspace Clippy with warnings denied, then Rust tests excluding the desktop                                        |
| `pnpm verify:desktop`   | Desktop crate tests                                                                                                 |
| `pnpm verify:dashboard` | ESLint and Node tests, TypeScript, unit tests, Chromium layout tests and a production build of the checked-in files |

After preflight, `pnpm verify` runs the dashboard alongside the backend followed by the desktop. The Rust checks share one Cargo target directory, so they run in sequence. Either chain can fail verification. Ctrl+C stops both chains and reports an interrupted run.

All-target Clippy enables test features such as `core/test-support`. A second pass checks libraries and binaries with production dependencies so test-only APIs cannot slip into application code. Both passes use the development profile with debug assertions. Run `pnpm rust:check` for a standalone compiler check.

Verification builds only the production dashboard and never regenerates the checked-in contract. Run `pnpm dashboard:build:checked` for that build alone or `pnpm dashboard:build` to regenerate the contract and build the development configuration.

Linux CI runs on every pull request, push to `main` and manual dispatch. Preflight gates three parallel jobs in separate checkouts. The Linux `check` job requires all four groups to pass, including the backend job's isolated Secret Service tests. The backend job fails if the Linux ACL test runs as root or skips its assertions. A new push to a PR cancels its previous run.

Run `pnpm workflows:check` to check workflow pins, verification and release dependencies. When updating an action, verify the upstream release tag and use its full commit hash with a same-line `# vX.Y.Z` comment. For annotated tags, use the peeled commit. Update all references to that repository together. The check validates the format and consistency offline. It cannot establish the provenance of a new commit.

When updating Rust, check that the locked rust-overlay provides the release for both Nix shells. Compare `rustc -Vv`, `cargo -V`, `rustfmt --version` and `cargo clippy -V` with the CI logs on Linux, macOS and Windows.

For Windows-specific backend coverage from macOS or Linux:

```bash
pnpm core:test:windows                        # host-runnable Windows logic tests
nix develop .#windows -c pnpm win:check       # full Windows target Clippy check
```

The Windows VM image provisions stable Rust. After syncing the repository, run `rustup toolchain install` in `C:\vagrant` inside the VM to install the pinned toolchain for its native architecture. The Windows Nix shell adds the `x86_64-pc-windows-msvc` cross target.

Follow the [Windows testing workflow](docs/testing-windows-on-mac.md) and [VM setup](infra/windows-vm/README.md).

Windows and macOS run on the prepared commit inside Release and by hand on a branch. Use `gh workflow run windows.yml --ref <branch>` or `gh workflow run macos.yml --ref <branch>`. A newer manual run of the same workflow on that branch cancels its predecessor. Release runs are separate. Both systems check the whole workspace and exercise the real credential store. macOS compiles the Keychain tests before creating a temporary keychain and runs them without dialogs under a two-minute timeout.

The maintainer dispatches Windows for changes to Windows-gated code, file and path handling,
the desktop crate or the secret store, and macOS for macOS or Keychain changes. See also the
[manual desktop checks](desktop/README.md#manual-checks).

**Never run tests against a user's store or config key.** Ordinary tests use test support with
no OS store. Only the dedicated [real-store tests](core/tests/real_secret_store.rs) with
`real-store-tests` may use their own isolated item. macOS requires a separate keychain file
(`ACTIVITY_LOG_TEST_KEYCHAIN`). Windows and Linux require a CI runner with `CI=true` and
`ACTIVITY_LOG_REAL_STORE_TESTS=1`. Follow the [store rules](core/AGENTS.md#secrets-vault).

### Routine dependency updates

Before activating [Renovate](renovate.json), confirm that Dependabot owns alerts and security updates, review open security fixes, and authorize repository access and the Dependency Dashboard issue separately. Check that the host can refresh all three locks, including Nix. Pause routine updates if they overlap security work. Keep security fixes enabled.

Renovate groups routine Cargo, pnpm (including the catalog) and Actions changes separately on Mondays UTC. Majors and breaking pre-1.0 changes stay separate. Dashboard requests can bypass the schedule.

Require human review and green CI on the final commit. For changes to any Cargo manifest or `Cargo.lock`, also run `windows.yml` and `macos.yml` manually on the reviewed branch. Require both runs to pass on the final commit before merge. Repeat after any branch refresh.

Preserve exact pins, check the corresponding workspace lock and reject unexplained transitive changes. Stop on a moved action tag and verify its provenance independently. Maintain Node 24, pnpm 10, git-cliff, runner images and action inputs by hand.

Coordinate `tauri`, `tauri-build`, `tauri-plugin-*`, `webview2-com` and `@tauri-apps/*` updates by hand. The Tauri CLI checks that the Rust `tauri` crate and JavaScript `@tauri-apps/api` resolve to the same major and minor versions. Review the manifests, pnpm catalog, `Cargo.lock` and `pnpm-lock.yaml` together.

Other updates can still move transitive dependencies. Hold any such Tauri changes for the same review. Upgrade the Tauri CLI with its NSIS template and [signer pins](RELEASING.md#update-signing) under separate provenance review.

Approve Rust and Nix branches explicitly in the Dependency Dashboard. For either change, record the final commit and locked rust-overlay revision. Run `nix develop --no-update-lock-file .` and `nix develop --no-update-lock-file .#windows`.

Record both shells' `rustc -Vv`, Cargo, rustfmt and Clippy results. Check the exact Rust pin and compare with CI as above. Record a passing `pnpm win:check` for `x86_64-pc-windows-msvc` in the Windows shell. Hold Rust until the locked overlay supplies it. Repeat after any branch refresh.

Review `aes-siv`, `aes`, `cmac` and `ctr` together by hand. For Cargo manifest or lock changes, inspect `cargo tree --locked -p core -e normal -f '{p} {f}'` on each supported target. Confirm the production `aes-siv` edges resolve to the exact direct pins and all four resolved crates have `zeroize`. Reject splits in this chain. Unrelated duplicate transitive dependencies do not establish a split.

### Chromium for layout tests

Run these commands from the repository root after `pnpm install`. Repeat the browser installation when Playwright changes its Chromium version.

**Linux** uses full Chromium in headless mode. The separate headless shell can lose mouse hover support after a test turns off touch emulation. Install the browser and its system dependencies on a supported Linux distribution. Installing system packages may require sudo.

```bash
pnpm --dir dashboard exec playwright install --with-deps --no-shell chromium
```

Select Playwright’s Chromium in each new shell before verification. Angular also uses this selection for subsequent `pnpm dashboard:test:layout` and `pnpm verify:dashboard` runs in that shell.

```bash
chrome=$(cd dashboard && node -p "require('playwright').chromium.executablePath()") &&
  test -f "$chrome" && test -x "$chrome" &&
  export CHROME_BIN="$chrome" &&
  pnpm verify
```

**macOS and Windows** use the headless shell. Install it with `pnpm dashboard:browsers`.

## Pull requests

- **One problem per pull request.** Include everything that fix needs (Rust, the generated contract,
  the dashboard, tests, docs); put a cleanup or a second fix in its own.
- **Tests that fail without the change.** They assert kinds and results, not wording.
- **Show that it works.** Say how you found the problem, how you checked the fix and what you saw.
  For UI changes add before and after screenshots, and a short recording for motion. Use demo data,
  never your real commits, issues or meetings, and upload them to the pull request rather than
  committing them.
- **Commit messages** follow [Conventional Commits](https://www.conventionalcommits.org):
  `fix(gitlab): …`, `feat(dashboard): …`, `docs: …`. The changelog is generated from them
  (`cliff.toml`).
- **Coding agents** are welcome. Say in the description which model and tool wrote the change; you
  are still the one who answers for it in review.

By contributing you agree that your contribution is licensed under the [MIT License](LICENSE).
