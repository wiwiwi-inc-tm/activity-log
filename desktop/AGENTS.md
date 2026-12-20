# desktop/AGENTS.md

Apply [root rules](../AGENTS.md) and these rules together.

## Capabilities

- Keep the [packaged content policy and native checks](README.md#desktop-content-security-policy) in sync with Tauri IPC and Angular. Use component stylesheets for static styles. Angular writes static host styles as inline attributes, which a style nonce cannot authorize.
- The webview's capabilities grant no `shell:`, `opener:`, `updater:` or `process:` permission. Updates, notifications and window state are called from Rust only. One test checks every capability file for updater and process. The shell and opener test reads only `default.json`; extend it for a new capability file
- The one notification permission is the page's `window.Notification` permission query; the page never notifies. Window state never saves visibility or decorations

## Timeline Find

- Direct Find stays in the dashboard. Only the main desktop window can check, install or remove the optional model and call `find_related`.
- Only **Download and enable** may start a model download. Keep the pinned HTTPS destinations, byte bounds, digest checks and atomic cache installation in `src/related/install/`. Never send queries or titles with a download. Opening a local model rechecks it. Removal drops the in-memory model under the search lock and deletes its file.
- The model files in `resources/univo/` are for tests and training. Keep them out of production builds.

## Local fixes (`src/fix_action/`)

- `open_local_fix` decodes its request strictly (typed connection and target, no URL or argument) and acts only in the main window on macOS, only for the exact action the host currently publishes for that connection
- It runs `/usr/bin/open` with constant arguments: the Automation and Files & Folders panes, or Outlook's bundle ID
- Require a button click for activation. Keep rechecks manual.

## Updates (`src/updater/`)

- Only `tauri-plugin-updater` from Rust, for the fixed `manifest_url` (`core/src/update/`). The client is `https_only` for every request, redirect and download address
- `Off` stays for the process's life and sends no request. Otherwise `start` (from `setup`) schedules a check after 5 s. Each completed check, manual or scheduled, sets the next deadline 1 h later for `offline` or 24 h later for every other outcome. The scheduler sleeps at most 60 s between comparisons. UTC counts suspend time and monotonic elapsed time bounds a backward clock adjustment. Under the state lock it admits one due check, skips missed intervals and waits another poll on refusal (busy or ready). `Phase` projects to `UpdateState`; its `Offer` holds the plugin's `Update` and the `UpdateOffer` (`notes` from the manifest's `notes`, `None` when blank).
- Downloading and installing each need the user's explicit step. A download takes only the offered version, an install only the `ready` one. Other commands are refused (`Off`, `Busy`, `Stale`). Installing may show a system password or elevation prompt
- Only the owning worker can publish progress or settle its operation. An observer handles a failed join. A safe install failure (including `PreviousAppNotRestored`, with details in Logs) keeps the offer for an explicit new download. A panic or cancellation after installer entry, or a deb/rpm I/O error that could follow launch, leaves `Phase::InstallUncertain` for the process lifetime. Its visible failure carries no offer and all checks, downloads and installs are refused as busy.
- The bytes are verified against the one `plugins.updater.pubkey`, with `requireSignedVersion: true`, on download and again on install. No second key
- `desktop/tauri.release.conf.json` (`bundle.createUpdaterArtifacts: true`) is added only by Release's builds (`--config tauri.release.conf.json --no-sign`, with signing on a separate runner), and `release.py check` requires the setting there and refuses it in any other config
- `check-update-files` (`cli/src/bin/`) must pass against the staged files: exactly the five platforms, each URL under the release tag's asset prefix (`core/src/update/`) naming its own target's installer, each signature verifying for that version. Release workflow and checker edits keep this
- Signing with the production key runs only on `main` in the `release` environment. Branch dry runs use a throwaway key ([RELEASING.md#update-signing](../RELEASING.md#update-signing))
- Logs carry no addresses or signatures. Failures are mapped by variant, never by text

## Windows installer (`installer/`)

- Install for the current user and open the app unelevated. An older setup refuses to replace a newer version (`allowDowngrades: false`)
- Removing settings and cached activity is opt-in on uninstall. It walks the folders itself and removes a junction or link as a link, never following a reparse point
- Our changes to `installer.nsi` stay between `; >>> activity-log` and `; <<< activity-log`. Check the template with `template.sh check`
