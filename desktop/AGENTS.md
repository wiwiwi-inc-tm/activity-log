# desktop/AGENTS.md

Path-specific rules for `desktop/`. Root [AGENTS.md](../AGENTS.md) applies too.

## Capabilities

- The webview's capabilities grant no `shell:`, `opener:`, `updater:` or `process:` permission. Updates, notifications and window state are called from Rust only. One test checks every capability file for updater and process. The shell and opener test reads only `default.json`; extend it for a new capability file
- The one notification permission is the page's `window.Notification` permission query; the page never notifies. Window state never saves visibility or decorations

## Local fixes (`src/fix_action/`)

- `open_local_fix` decodes its request strictly (typed connection and target, no URL or argument) and acts only in the main window on macOS, only for the exact action the host currently publishes for that connection
- It runs `/usr/bin/open` with constant arguments: the Automation and Files & Folders panes, or Outlook's bundle ID
- Activation is an explicit button. Rechecking stays manual

## Updates (`src/updater/`)

- Only `tauri-plugin-updater` from Rust, for the fixed `manifest_url` (`core/src/update/`). The client is `https_only` for every request, redirect and download address
- Downloading and installing each need the user's explicit step. A download takes only the offered version, an install only the `ready` one. Other commands are refused (`Off`, `Busy`, `Stale`). Installing may show a system password or elevation prompt
- The bytes are verified against the one `plugins.updater.pubkey`, with `requireSignedVersion: true`, on download and again on install. No second key
- `check-update-files` (`cli/src/bin/`) must pass against the staged files: exactly the five platforms, each URL under the release tag's asset prefix (`core/src/update/`) naming its own target's installer, each signature verifying for that version. Release workflow and checker edits keep this
- Signing with the production key runs only on `main` in the `release` environment. Branch dry runs use a throwaway key ([RELEASING.md#update-signing](../RELEASING.md#update-signing))
- Logs carry no addresses or signatures. Failures are mapped by variant, never by text

## Windows installer (`installer/`)

- Install for the current user and open the app unelevated. An older setup refuses to replace a newer version (`allowDowngrades: false`)
- Removing settings and cached activity is opt-in on uninstall. It walks the folders itself and removes a junction or link as a link, never following a reparse point
- Our changes to `installer.nsi` stay between `; >>> activity-log` and `; <<< activity-log`. Check the template with `template.sh check`
