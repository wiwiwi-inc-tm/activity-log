# Desktop app

Choose the bundle for your machine from [GitHub Releases](https://github.com/wiwiwi-inc-tm/activity-log/releases)
when published. Use the x64 setup on Windows, the arm64 DMG on macOS (copy the app to Applications)
or an x64 AppImage, DEB or RPM on Linux. On Linux read the [update precautions](#updating-the-app)
before choosing a package.

Follow [Getting started](../README.md#getting-started) for your first connection. The app opens
while sources are checked and the last 30 days are collected. See the [dashboard guide](../dashboard/README.md)
for views, filters, Settings, shortcuts and exports.

## Build from source

After [setup](../CONTRIBUTING.md#setup), run `pnpm desktop:build` from the repository root.
Find the bundle under `target/release/bundle/`. To develop with separate defaults, run
`pnpm desktop:dev` on the [dev profile](../CONTRIBUTING.md#dev-profile). Set `ACTIVITY_LOG_DEVTOOLS=1`
for that command to open the web inspector.

## Offline Find

Direct Find works without a model. **Settings → General → Smart suggestions → Download
and enable** downloads the [Univo model](resources/univo/ATTRIBUTION.md) from Hugging Face.
Only this action starts a download. The app verifies the size and SHA-256 of each file
before installing 15,267,949 bytes in the profile’s OS cache folder. Clearing the cached model turns suggestions off. The copies in
this repository are for tests and training only.

After restart the first search verifies and loads the local model on a background thread.
Only the model stays in memory between searches. **Turn off and remove model** clears
it from memory and deletes the download. If loading fails, direct matches remain available.
To replace a damaged download, remove the model and enable suggestions again.

A small classifier scores the query embedding for activity overviews, people, greetings
and topic searches. Uncertain queries use title similarity. The dashboard resolves names
and local dates against the selected activity. No training happens on user data.

The main window sends `find_related` a nonblank query and up to 256 nonblank titles per
call, each at most 512 UTF-8 bytes. The command returns an intent or up to five zero-based
positions with cosine similarity of at least 0.55, highest first. Ties keep input order.
A second request while a worker is running returns `busy`, even if the caller stopped waiting.

To retrain after editing the [synthetic examples](examples/find-training.txt), run these
commands from the repository root. Only the trained coefficients ship with the encoder.

```sh
cargo run --locked -p activity-log-desktop --example train_find > target/find-weights.in
cp target/find-weights.in desktop/src/related/weights.in
cargo test --locked -p activity-log-desktop --lib related::
```

## Native controls

- **Platform chrome:** macOS uses an overlay title bar with traffic lights over the header; Windows uses a frameless window with custom caption buttons and Windows 11 snap layouts over the maximize button.
- **Window state:** Reopens at your last size, position, maximized, or fullscreen state.
- **Context menu:** Suppresses the default web view right-click menu except inside text fields and over selected text.
- **macOS menu bar:** The app's commands (Collect, Export, Filter Activity, the views, Back, Settings, and Keyboard Shortcuts) sit in the menu bar with their shortcuts, next to the standard macOS items; items grey out when they do not apply, and the current view is checked.
- **Notification when a long collection ends:** When a collection that took 20 seconds or more finishes or fails while the window is in the background, the desktop app shows a system notification. Stopped collections show none.

## Permissions and recovery

Open the affected connection in **Settings**. The macOS buttons below act only when you choose
them. After fixing the problem, choose **Check again** yourself and inspect **Settings → Logs**.

- **Git on macOS.** If the system denies access to a root folder, choose **Open Files & Folders settings** when offered. Grant access to that folder or choose a readable [Git root](../core/README.md#git).
- **Outlook on macOS.** For an Automation refusal, open Automation settings from the source card and allow Activity Log to control Outlook. For a stopped app, choose **Open Outlook**. Wait for Outlook and its signed-in Exchange account to be ready.
- **Outlook on Windows.** Open classic Outlook from Start. Run both apps without elevation at the same privilege level. New Outlook lacks COM support. Use a published [Calendar feed](../core/README.md#calendar) instead.
- **Secrets.** For a locked or unavailable secure store, see [key storage and recovery](../core/README.md#secrets).

## Deep links

The desktop app handles `activity-log://` links using the same paths and query parameters as the [dashboard](../dashboard/README.md#links-and-history):

| Link                                                    | Opens                                |
| ------------------------------------------------------- | ------------------------------------ |
| `activity-log://day/2026-11-17?q=standup`               | Day view on 17 November              |
| `activity-log://timeline?from=2026-10-01&to=2026-11-17` | Timeline, collecting that range      |
| `activity-log://week/2026-11-16?settings=logs`          | Week view with Settings open on Logs |

Links must percent-encode `#` as `%23` and `+` as `%2B` (event IDs can contain both). Deep links bring the running window to the front (on Windows and Linux, a second launch forwards its link to the running instance and exits). Links only navigate. The app drops unknown views, invalid parameters and uncollectable ranges. A valid range can trigger collection. Links cannot edit settings.

The `activity-log:` scheme is registered by the packaged app bundle on macOS (not `pnpm desktop:dev`) and by the installer on Windows; debug builds on Windows and Linux register it on startup.

## Updating the app

Open **Settings** to see your installed version at the bottom of the menu. If no update is pending, choose **Check for updates**. Hover over the update icon in either menu or focus it to see the available version and any error.

Activity Log checks GitHub Releases for newer stable versions 5 seconds after startup. After each check, including a manual one, it waits 24 hours, or 1 hour if offline. Time asleep counts. A download, installation or pending restart can delay the next check.

When an update is available, an icon appears beside **Settings** in the sidebar and in the Settings menu. In the narrow rail the icon appears below **Settings**. On a phone-width window, open the **Settings** tab to see the version and update controls.

You choose when to download and install each update.

1. Click the circled download arrow in either menu. A dialog shows the version and its release notes. **Download** starts the download. **Not now** closes the dialog, and the offer stays.
2. While the update downloads, the icon is a progress circle. The download counts as done only once its signature checks out.
3. The icon turns into an install icon. Click it and choose **Update and restart**. The app installs the update and restarts. Your settings, sources, secret key and cached activity stay. **Cancel** keeps the downloaded update ready until you quit. The app offers it again at startup.

Hover over the circular arrow in **Settings** to see why a check failed. If a download or installation fails and it is safe to try again, the offer stays. Open **Settings › Logs** for details.

If Activity Log cannot tell whether the installer finished, the sidebar shows a warning and the **Settings** menu explains why further updates are blocked for this session. The installer may still be running. Verify its status and the installed version before attempting another update.

Installation depends on the package.

| Installed from         | Update                                                                                                                                                                  |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Windows setup (`.exe`) | The new setup runs in passive mode: its progress window shows, then Activity Log opens again. It installs for your account only, so Windows asks for no admin password. |
| macOS (`.dmg`)         | The `.app` is replaced where it is and restarts. If your account cannot write to it, macOS asks for an administrator password.                                          |
| Linux AppImage         | The `.AppImage` file is replaced where it is. No password.                                                                                                              |
| Linux DEB or RPM       | The package is installed as root with `dpkg -i` or `rpm -U`, so the system asks for your password. The dialog says so.                                                  |

Updates are off in a build that was not installed from a release: the [dev profile](../CONTRIBUTING.md#dev-profile) (`pnpm desktop:dev`), `cargo run`, or a macOS executable run from outside its `.app`. Hover over the information icon in **Settings** to see why.

- **On macOS** each update is a new build to the system, so the keychain asks once more whether Activity Log may use its key; choose **Always Allow**. If you use the Outlook source, macOS may ask again for permission to control Outlook.
- **On Linux with a DEB or RPM,** the password request goes through PolicyKit (`pkexec`) first. If you cancel it or it fails, a second password dialog (zenity or kdialog) may follow, and last a plain `sudo`. When you started Activity Log from a terminal, that `sudo` waits for your password in the terminal. If every attempt fails, the update tooltip in **Settings** explains the failure.

**Update trust.** The app reads the latest manifest from this repository's GitHub Releases.
All requests and redirects require HTTPS. The manifest, notes and download addresses are unsigned.
Notes display as plain text. The updater verifies the file and signed version against its embedded
key both on download and at installation. The entire download is held in memory. Read the
[security limits](../SECURITY.md#intended-behaviour), especially for DEB and RPM. Another process
could replace a staged package before privileged installation. Choose AppImage or install packages
manually if that risk matters to you. Maintainers should follow [Update signing](../RELEASING.md#update-signing).

## Manual checks

These checks require the relevant OS, permissions and test data. They are separate from
[automated verification](../CONTRIBUTING.md#verification). Use disposable test accounts or a VM.
Keep real activity and credentials out of evidence.

- **macOS.** Check a refused and then allowed Git folder, Outlook stopped and running, Automation denial and recovery, and a known meeting's busy status and description. For Keychain coverage use only the [isolated keychain tests](../CONTRIBUTING.md#verification). The opt-in [Outlook timing check](../core/src/collect/outlook/macos/tests.rs) reads the running Outlook's last 90 and 365 days. With a dedicated test calendar, set `OUTLOOK_MIN_BODIES` and `OUTLOOK_MIN_STATUSES` to known lower bounds for the last 90 days before running `cargo test -p core --lib outlook_timing -- --ignored --nocapture`.
- **Windows.** In a [Windows test environment](../docs/testing-windows-on-mac.md), check classic Outlook stopped and running, compare System events with Event Viewer and confirm a known WSL commit. Check a fresh per-user installation, update in place with settings and cached activity retained, downgrade refusal, then uninstall with and without data removal on separate disposable installs.
- **Linux.** Check the AppImage replacement and restart. For DEB and RPM, verify the elevation warning, cancellation and retry on an isolated machine. If all prompts fail, look for the failure in General and Logs and confirm the offer remains available.

### Desktop content security policy

Tauri serves the packaged dashboard with a default-deny Content Security Policy (CSP). It permits bundled scripts, styles, fonts and images, and limits connections to Tauri IPC. Tauri hashes the inline startup scripts and replaces the `ngCspNonce` placeholder on `app-root` so Angular can add component styles.

Desktop development loads Angular's `devUrl` without the packaged policy. The same [meeting image rules](../dashboard/README.md#filtering-source-chips-and-entry-details) apply in both modes.

Before shipping a policy or transport change, test the exact candidate packages offline with isolated profiles and synthetic data on Linux WebKitGTK, macOS WKWebView and Windows WebView2. Record the effective response policy and console output from startup through reload on each platform.

- Check that the hashes cover both inline scripts, each Angular `<style>` element has a permitted nonce, and the root nonce changes on reload. Verify the splash, themes, overlays, icons, fonts, keyboard navigation and deep links.
- Exercise settings, export, events and updater state. Confirm IPC requests use `ipc://localhost` on Linux and macOS and `http://ipc.localhost` on Windows. Reject any `IPC custom protocol failed` warning. Tauri can retry via `postMessage` and make a blocked command appear to work.
- Verify that an unauthorized connection, script and frame are blocked. Only these deliberate probes may cause CSP violations. Check that viewing a meeting makes no remote image request and that only explicit activation hands an eligible URL to the browser. Repeat the image check and verify hot reload in desktop development.

Block shipment if evidence is missing, a check fails or an exception is unexplained. Keep the last verified build until the fix passes on all three platforms.

## Native integration

The [Tauri shell](src/lib.rs) registers the [Rust commands](../core/src/ipc/) used by the dashboard.
It needs no HTTP server. The dashboard subscribes to [runtime events](src/runtime_events/) before
reading `get_runtime_state`. Like the [web stream](../api/README.md#live-event-stream), this carries
collection and provider changes, including external edits to `config.toml`. Follow the [capability
and updater rules](AGENTS.md). Run `pnpm verify:desktop` from the repository root.

## Windows installer

The Windows installer takes one click. A small window installs Activity Log for the current user into `%LOCALAPPDATA%\Activity Log` (or the folder `/D=` names), then opens it. It asks only when needed (Activity Log is open; a newer version is installed, which it refuses), and the uninstaller asks whether to also delete your settings and cached activity. Its window and pages are `desktop/installer/one-click.nsh`, on our copy of Tauri's NSIS template (`desktop/installer/installer.nsi`, with our changes between `; >>> activity-log` markers). `pnpm desktop:build:windows` and the Windows CI build first check that the template copy is the installed Tauri CLI's. When a Tauri update changes the bundler, compare and merge its template.

Cross-build the Windows NSIS installer from the repository root with `nix develop .#windows -c pnpm desktop:build:windows`. The template check runs offline. Diff and merge download upstream templates. For the merge, substitute
the new tauri-bundler version for `VERSION`, resolve conflicts and update the recorded versions in
[the script](installer/template.sh) and the [template header](installer/installer.nsi).

```bash
nix develop -c desktop/installer/template.sh check
desktop/installer/template.sh diff
desktop/installer/template.sh merge VERSION
```

On Windows, Tauri CLI 2.13 looks for `makensis.exe` in `NSIS_PATH` or `PATH` before downloading NSIS. `NSIS_PATH` points to the directory containing the compiler.

## Icons

From the repository root, run the Tauri CLI in its own package. The input and output below are
relative to `desktop/`.

```bash
pnpm --dir desktop exec tauri icon ../dashboard/src/favicon.svg -o icons
```

Restore the macOS icon's inset with the [macOS icon instructions](icons/source/README.md)
from `desktop/icons/source/`. Then return to the repository root, redraw the installer icon
for every display scale and commit the generated assets.

```bash
nix shell --inputs-from . nixpkgs#python3 nixpkgs#imagemagick -c python3 desktop/installer/generate-images.py
```
