<p align="center">
  <img src="dashboard/src/favicon.svg" width="96" alt="Activity Log logo">
</p>

<h1 align="center">Activity Log</h1>

<p align="center">
  A local activity timeline for developers. Collects your Git commits, GitLab events, GitHub activity, Jira issues (Cloud and Data Center), calendar meetings, system sessions, and Figma activity into one private desktop app, web dashboard, or CLI report.
</p>

<p align="center">
  <a href="#why-activity-log">Why Activity Log</a> ·
  <a href="#getting-started">Getting started</a> ·
  <a href="#features">Features</a> ·
  <a href="#sources-in-detail">Sources</a> ·
  <a href="#configuration">Configuration</a> ·
  <a href="#cli">CLI</a> ·
  <a href="#api">API</a> ·
  <a href="#development">Development</a> ·
  <a href="#license">License</a>
</p>

<p align="center">
  <img src="pics/workweek.png" alt="Work week view in the Light theme">
</p>

<p align="center"><sub>Work week view. All screenshots use demo data.</sub></p>

## Why Activity Log

Reconstructing a week of work usually means hopping across Git logs, GitLab, GitHub, Jira, calendars, and Figma. Activity Log puts all of it in one place without sending your history to a third party.

- **One timeline across your sources.** Combines local Git commits, GitLab and GitHub activity, Jira Cloud and Jira Data Center issues, Outlook meetings, ICS calendar feeds, OS boot/sleep history, and Figma edits and comments. Each local Git row can absorb a matching event from each code host.
- **Local and private.** Everything runs on your machine. Nothing leaves your computer except requests to the servers you configure. Your config file and per-day cache are written as owner-only files.
- **Fast and live.** The app opens immediately without blocking on slow servers. Provider startup checks run in the background, entries stream in live as each source finishes, and remote API sources cache completed days on disk.
- **Desktop app, web dashboard, or CLI.** Run the Tauri desktop app on macOS, Windows, or Linux, use the browser dashboard against the local Rocket API, or export Markdown and JSON straight from the command line.

## Getting started

Packaged desktop builds are available from [GitHub Releases](https://github.com/wiwiwi-inc-tm/activity-log/releases) once a release is published, and [update themselves](#updating-the-app) from there. To build from source, follow the steps below.

### Requirements

- [Rustup](https://rustup.rs/) 1.28 or newer, or [Nix](https://nixos.org). Both read the pinned compiler, rustfmt and Clippy from [`rust-toolchain.toml`](rust-toolchain.toml).
- [Node.js](https://nodejs.org) `^22.22.3`, `^24.15.0`, or `>= 26`
- [pnpm](https://pnpm.io) `>= 10`
- Windows or macOS for the local Outlook and System sources

### Setup

```bash
git clone https://github.com/wiwiwi-inc-tm/activity-log.git
cd activity-log
rustup toolchain install  # or enter the development shell with nix develop
pnpm install
```

### Install

Build the desktop app and install the `activity-log` CLI from the checkout:

```bash
pnpm desktop:build                                       # the desktop app, under target/release/bundle/
cargo install --path cli --bin activity-log --locked   # the CLI, into ~/.cargo/bin
```

A new install starts with no sources. Add them from **Add source** in the desktop app, or from the CLI:

```bash
activity-log sources add git
activity-log sources add gitlab
```

### Run

| Mode                | Command                           | What it starts                                                       |
| ------------------- | --------------------------------- | -------------------------------------------------------------------- |
| Desktop app (Tauri) | the app `pnpm desktop:build` made | Angular UI in a desktop window backed directly by Rust commands      |
| CLI                 | `activity-log --range week`       | Writes `logs/activity_log.json` (`--format markdown` writes a `.md`) |
| Web dashboard + API | `pnpm dev`                        | Rocket API on `http://localhost:3001`, Angular app on `:3200`        |

`pnpm dev`, `pnpm desktop:dev`, `pnpm api:start` and `pnpm cli:collect` are for development: they run debug builds on the [dev profile](#dev-profile), with their own settings and secrets, never the installed app's.

On startup, Activity Log collects the last 30 days automatically. Change the date range in the header at any time to run a new collection; typed dates are parsed day-first (`03/05/2026` is 3 May).

### Updating the app

The desktop app checks GitHub Releases for a newer version 5 seconds after it starts, then once a day while it runs. It offers only stable versions newer than the one installed. **Settings › General › Updates** shows the installed version, where updates stand and **Check for updates**.

When an update is out, an update icon appears at the bottom of the sidebar, beside **Keyboard shortcuts** (in the narrow rail, above **Settings**), with the tooltip `Update available: Activity Log <version>`. On a phone-width window, which has no sidebar, the update shows in **Settings › General** only, with the same steps.

Nothing is downloaded or installed until you choose it, in the app:

1. Click the icon, or **Download…** in Settings. A dialog shows the version and its release notes. **Download** starts the download. **Not now** closes the dialog, and the offer stays.
2. While the update downloads, the icon is a progress circle. The download counts as done only once its signature checks out.
3. The icon turns into an install icon. Click it, or **Install and restart…** in Settings, and choose **Update and restart**. The app installs the update and restarts. Your settings, sources, secret key and cached activity stay. **Cancel** keeps the downloaded update ready until you quit; the next start offers it again.

A failed check (no network, GitHub busy) shows only in **Settings › General**, with its reason; the views show no error. A failed download or install keeps the offer, so you can try again, and the Logs pane has the detail.

How the update installs depends on what you installed:

| Installed from         | Update                                                                                                                                                                  |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Windows setup (`.exe`) | The new setup runs in passive mode: its progress window shows, then Activity Log opens again. It installs for your account only, so Windows asks for no admin password. |
| macOS (`.dmg`)         | The `.app` is replaced where it is and restarts. If your account cannot write to it, macOS asks for an administrator password.                                          |
| Linux AppImage         | The `.AppImage` file is replaced where it is. No password.                                                                                                              |
| Linux DEB or RPM       | The package is installed as root with `dpkg -i` or `rpm -U`, so the system asks for your password. The dialog says so.                                                  |

Updates are off in a build that was not installed from a release: the [dev profile](#dev-profile) (`pnpm desktop:dev`), `cargo run`, or a macOS executable run from outside its `.app`. **Settings › General** says why.

- **On macOS** each update is a new build to the system, so the keychain asks once more whether Activity Log may use its key; choose **Always Allow**. If you use the Outlook source, macOS may ask again for permission to control Outlook.
- **On Linux with a DEB or RPM,** the password request goes through PolicyKit (`pkexec`) first. If you cancel it or it fails, a second password dialog (zenity or kdialog) may follow, and last a plain `sudo`. When you started Activity Log from a terminal, that `sudo` waits for your password in the terminal. If every attempt fails, **Settings › General** says the system didn't install the update.

## Features

### Desktop app and live updates

The Tauri desktop app runs on macOS, Windows, and Linux using the same Angular interface as the web dashboard:

- **Platform chrome:** macOS uses an overlay title bar with traffic lights over the header; Windows uses a frameless window with custom caption buttons and Windows 11 snap layouts over the maximize button.
- **Window state:** Reopens at your last size, position, maximized, or fullscreen state.
- **Context menu:** Suppresses the default web view right-click menu except inside text fields and over selected text.
- **macOS menu bar:** The app's commands (Collect, Export, Filter Activity, the views, Back, Settings, and Keyboard Shortcuts) sit in the menu bar with their shortcuts, next to the standard macOS items; items grey out when they do not apply, and the current view is checked.
- **Notification when a long collection ends:** When a collection that took 20 seconds or more finishes or fails while the window is in the background, the desktop app shows a system notification. Stopped collections show none.
- **Live updates without polling:** Both the desktop app (via Tauri events) and the web dashboard (via server-sent events on `GET /api/events`) receive source status and collection updates as they happen, including edits made to `config.toml` outside the app.
- **Meeting images** never load automatically in the desktop app. For Outlook and Calendar descriptions, the app shows the alternative text or “Image” and offers **Open image in browser** for HTTPS images without embedded credentials. Opening one can contact the image host. The web dashboard still loads eligible images inline as you scroll.

### Four views

Switch between **Timeline** (newest day first), **Day**, **Work week** (Monday–Friday), and **Week** (Monday–Sunday). The three calendar views provide previous, Today, and next controls plus vertical zoom.

- **Meeting time:** Calendar views sum Outlook and Calendar meeting durations per local day and per shown week. Overlapping meetings count once, overnight meetings split across both days, and only visible sources are counted. Busy, working-elsewhere, and unspecified meetings count as busy; tentative time appears separately (`5h 30m · +1h tentative`) excluding overlap with busy meetings; free and out-of-office meetings count as zero.
- **Busy status and current time:** Tentative meetings render hatched and free meetings outlined in calendar views (and tagged in Timeline). A live accent line marks the current time across today's column and updates every minute.
- **Adaptive Timeline index:** When Timeline overflows and spans at least two days with events, an index rail runs along its right edge from the newest day with events to the oldest (including empty days between them). As the span grows, the rail adapts from day numbers to Monday labels, event-count bars, and finally month, quarter, or year rows. Click or drag to jump; from the keyboard, <kbd>↑</kbd>/<kbd>↓</kbd> step between days with events, <kbd>Page Up</kbd>/<kbd>Page Down</kbd> jump a week on day rails or a month on month rails, <kbd>Home</kbd>/<kbd>End</kbd> jump to the ends, and <kbd>Enter</kbd> focuses that day's first event.

<table>
  <tr>
    <td width="50%"><img src="pics/timeline.png" alt="Timeline view"><br><sub>Timeline</sub></td>
    <td width="50%"><img src="pics/day.png" alt="Day view"><br><sub>Day</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="pics/workweek.png" alt="Work week view"><br><sub>Work week</sub></td>
    <td width="50%"><img src="pics/week.png" alt="Week view"><br><sub>Week</sub></td>
  </tr>
</table>

### Filtering, source chips, and entry details

- **Instant filter:** Type in **Filter activity…** on Timeline (<kbd>/</kbd> to focus, <kbd>Esc</kbd> to clear) to match case-insensitively across commit messages, repositories, branches, GitLab projects, titles, and comments, GitHub titles, actions, comments, and commits, Jira keys and statuses, Figma file names, versions, and comments, and meeting titles, locations, organizers, and descriptions.
- **Source chips:** Every connection gets a chip with its label and entry count. Click to toggle a connection; double-click to isolate it, and double-click again to restore all sources.
- Open any entry to see its details. A local Git row can fold in a GitLab push and a GitHub commit with the same SHA. The detail panel shows a section for Git and each attached source.

<p align="center">
  <img src="pics/search.png" width="820" alt="Timeline filtered by the text order history">
</p>

<p align="center">
  <img src="pics/filter-solo.png" width="820" alt="Work week view showing only Outlook entries">
</p>

<p align="center"><sub>Work week after double-clicking the Outlook chip.</sub></p>

<table>
  <tr>
    <td width="50%"><img src="pics/detail.png" alt="Detail panel for a Jira entry opened from the Work week view"><br><sub>Entry detail panel</sub></td>
    <td width="50%"><img src="pics/timeline-detail.png" alt="Detail panel of a merged git/lab entry with Git and GitLab sections"><br><sub>Merged git/lab detail panel</sub></td>
  </tr>
</table>

### Multiple connections, startup checks, and Settings

Add Git, GitLab, GitHub, Jira, Calendar, and Figma as many times as you need—for example, two GitLab servers, multiple Jira instances, local Git alongside WSL distributions, or separate calendars. Outlook and System support one connection each.

- **Typed startup checks:** Each connection runs a non-invasive startup check in the background. When a check or collection fails, Settings names the specific problem (such as access refused, token permission missing, calendar link unavailable, server busy, server unreachable, timed out, not installed, not running, permission needed, or nothing to read), shows token setup links or calendar link guides when applicable, and offers **Check again** whenever re-checking can resolve it.
- **In-app editing with conflict handling:** In the desktop app, every connection has its own Settings pane with live backend validation, write-only secret fields, rename, and remove. If another tool (such as the CLI) edits `config.toml` while you have unsaved changes, Settings detects the conflict, shows what changed on disk, and lets you keep your changes or discard them. In the web dashboard, Settings shows connection status as read-only.
- **Diagnostics:** **Settings → Logs** displays the in-memory log of startup checks, collection runs, cache hits, and config saves, with warning/error filters, copy, and clear.

<table>
  <tr>
    <td width="50%"><img src="pics/settings-add.png" alt="Add source pane showing added counts and coming soon sources"><br><sub>Add source (desktop app)</sub></td>
    <td width="50%"><img src="pics/settings-gitlab.png" alt="GitLab source pane with startup check and connection settings in the desktop app"><br><sub>Source settings and startup check</sub></td>
  </tr>
</table>

<p align="center">
  <img src="pics/settings-logs.png" width="820" alt="Logs pane in Settings">
</p>

### Themes and phone layout

**Settings → General** includes eight themes: Light, Green, Lilac, Solarized, Dim, Mocha, Dark, and Midnight. Until you pick one, Activity Log follows your system light or dark preference automatically.

At widths of 640 px or less, navigation and Settings move to a bottom tab bar, source chips scroll horizontally, and event details and Settings sections open as full-screen sliding pages (disabled under reduced motion). Touch support respects screen safe areas, prevents tap flash and accidental zoom on form fields, and applies hover styles only to hovering pointers. On a touch screen, at any width, pulling Timeline down from the top collects the date range on screen again, as **Collect** does; a mouse, trackpad, or wheel never triggers it, and it is off while a collection runs or while details or Settings cover Timeline.

<p align="center">
  <img src="pics/theme-picker.png" width="820" alt="Theme picker in Settings, General">
</p>

<table>
  <tr>
    <td width="25%"><img src="pics/workweek.png" alt="Light theme"><br><sub>Light</sub></td>
    <td width="25%"><img src="pics/theme-green.png" alt="Green theme"><br><sub>Green</sub></td>
    <td width="25%"><img src="pics/theme-lilac.png" alt="Lilac theme"><br><sub>Lilac</sub></td>
    <td width="25%"><img src="pics/theme-solarized.png" alt="Solarized theme"><br><sub>Solarized</sub></td>
  </tr>
  <tr>
    <td width="25%"><img src="pics/theme-dim.png" alt="Dim theme"><br><sub>Dim</sub></td>
    <td width="25%"><img src="pics/theme-mocha.png" alt="Mocha theme"><br><sub>Mocha</sub></td>
    <td width="25%"><img src="pics/theme-dark.png" alt="Dark theme"><br><sub>Dark</sub></td>
    <td width="25%"><img src="pics/theme-midnight.png" alt="Midnight theme"><br><sub>Midnight</sub></td>
  </tr>
</table>

<table align="center">
  <tr>
    <td align="center"><img src="pics/phone-mocha.png" width="200" alt="Timeline at phone width in the Mocha theme"><br><sub>Timeline (Mocha)</sub></td>
    <td align="center"><img src="pics/phone-day.png" width="200" alt="Day view at phone width in the Light theme"><br><sub>Day (Light)</sub></td>
    <td align="center"><img src="pics/phone-detail.png" width="200" alt="Meeting detail page at phone width"><br><sub>Event details</sub></td>
    <td align="center"><img src="pics/phone-settings.png" width="200" alt="Settings tab at phone width"><br><sub>Settings tab</sub></td>
  </tr>
</table>

### Links and history

Every view, date range, filter, open event, and Settings section lives in the URL so reloads and links open the same state:

| Path or query                                                                        | What it opens                                                                              |
| ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------ |
| `/timeline` (`/` and unknown paths redirect here)                                    | Timeline view                                                                              |
| `/day/2026-11-17`, `/workweek/2026-11-17`, `/week/2026-11-17`                        | Calendar view on that local day; missing or invalid dates open today                       |
| `?q=review`                                                                          | Timeline filter text (cleared when switching views)                                        |
| `?from=2026-11-01&to=2026-11-14`                                                     | Collection range; collected on startup when valid (end after start, at most 10 years)      |
| `?settings=home`, `general`, `logs`, `add`, or `<source>/<name>` (e.g. `gitlab/oss`) | Settings open over the view (`home` lists sections on phones and shows General on desktop) |
| `?event=<source>/<connection>/<id>`                                                  | Event detail panel for that entry (or the open entry inside an `events` group)             |
| `?events=<key>&events=<key>`                                                         | Overlap group list for two or more entries (a single `events` value opens that entry)      |

**History and Back:**

- **Pushes a history entry:** switching views, changing days, opening Settings, opening a Settings section from the phone home list, opening event details or an overlap group, and opening an event from a group.
- **Replaces the current entry:** typing in the filter, changing the date range, switching Settings sections on wider screens, and stepping between events inside an overlap group.
- **Closing a layer:** closing Settings or event details steps back past all history entries that layer pushed, or replaces the URL if the layer was opened directly from a link or reload.
- Hidden source chips and calendar zoom stay out of the URL.

### Deep links

The desktop app handles `activity-log://` links using the same paths and query parameters as above:

| Link                                                    | Opens                                |
| ------------------------------------------------------- | ------------------------------------ |
| `activity-log://day/2026-11-17?q=standup`               | Day view on 17 November              |
| `activity-log://timeline?from=2026-10-01&to=2026-11-17` | Timeline, collecting that range      |
| `activity-log://week/2026-11-16?settings=logs`          | Week view with Settings open on Logs |

Links must percent-encode `#` as `%23` and `+` as `%2B` (event IDs can contain both). Deep links bring the running window to the front (on Windows and Linux, a second launch forwards its link to the running instance and exits). Links only navigate: unknown views, invalid parameters, and uncollectable ranges are dropped, and nothing is written.

The `activity-log:` scheme is registered by the packaged app bundle on macOS (not `pnpm desktop:dev`) and by the installer on Windows; debug builds on Windows and Linux register it on startup.

### Keyboard shortcuts

Press <kbd>?</kbd> anywhere, or choose **Keyboard shortcuts** at the bottom of the sidebar (on a phone, **Settings → General → Keyboard shortcuts**), for the reference of your platform: every command once, with all its keys, by where it works. The single keys work in the browser and in the desktop app alike; the desktop app adds the <kbd>⌘</kbd>/<kbd>Ctrl</kbd> chords, which a browser keeps for itself. Hold <kbd>Shift</kbd> on its own to see each control's key on it, then let go and press the key.

| Keys                                                                                    | Action                                                                                   | Where                         |
| --------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- | ----------------------------- |
| <kbd>R</kbd>; <kbd>⌘R</kbd> / <kbd>Ctrl+R</kbd>, <kbd>F5</kbd> on Windows and Linux     | Collect the date range on screen (the desktop chords also while typing)                  | Everywhere                    |
| <kbd>/</kbd>; <kbd>⌘F</kbd> / <kbd>Ctrl+F</kbd>                                         | Focus the Timeline's filter, switching to Timeline (keeping the range) from another view | Everywhere                    |
| <kbd>1</kbd>–<kbd>4</kbd>; <kbd>⌘1</kbd>–<kbd>⌘4</kbd> / <kbd>Ctrl+1</kbd>–<kbd>4</kbd> | Timeline, Day, Work week, Week                                                           | Everywhere                    |
| <kbd>,</kbd>; <kbd>⌘,</kbd> / <kbd>Ctrl+,</kbd>                                         | Settings                                                                                 | Everywhere                    |
| <kbd>P</kbd> / <kbd>N</kbd>, <kbd>T</kbd>                                               | Previous or next day (Day) or week (Work week, Week), and today                          | Day, Work week, Week          |
| <kbd>P</kbd> / <kbd>N</kbd>                                                             | Previous or next event of a group of overlapping events                                  | Event details                 |
| <kbd>?</kbd>                                                                            | Toggle the keyboard shortcuts dialog                                                     | Everywhere                    |
| <kbd>Esc</kbd>                                                                          | Close the topmost open layer (event details, or Settings on phone width)                 | Everywhere                    |
| <kbd>⌘[</kbd> on macOS, <kbd>Alt+←</kbd> on Windows and Linux                           | Back: from an event to its group, out of details or a Settings section, or previous view | Desktop app, not while typing |

Single keys never trigger while typing in a field or picking from a list. Keys follow what your layout prints on them, so on Dvorak or Colemak <kbd>R</kbd> is the key labelled R; on a Cyrillic, Greek or Hebrew layout a letter key works as the Latin letter in its place, so <kbd>R</kbd> and <kbd>⌘R</kbd> work there too. **Settings → General → Single-key shortcuts** turns every single key off (<kbd>/</kbd> and <kbd>?</kbd> included) for speech input or stray presses; <kbd>Esc</kbd> and the <kbd>⌘</kbd>/<kbd>Ctrl</kbd> chords stay. The setting is kept on the device, like the theme. On Windows, the desktop app disables WebView2's built-in reload, print, find, and back accelerators so these shortcuts reach the dashboard while standard editing and clipboard shortcuts continue to work.

<p align="center">
  <img src="pics/shortcuts-help.png" width="820" alt="Keyboard shortcuts help in the desktop app on macOS: each command with its ⌘ chord or single key, by where it works">
</p>

### Export

The header buttons export the current filtered view (including overnight meetings drawn on calendar views) as **Markdown** grouped by day in your local time zone or as a full **JSON** `ActivityLog` (`meta`, `summary`, `entries`). In the browser, files download as `activity-<first>-<last>.md` or `.json`; in the desktop app, export opens a native save dialog. Ranges span `[start, end)` up to 10 years.

```markdown
# Activity Summary — 2026-11-02 00:00 to 2026-11-07 00:00

Total: 70 events

## Friday, 6 November 2026

- **[gitlab]** merged: Order history page (16:05)
- **[calendar]** Weekly sync (16:00, 30m)
- **[git]** `web-portal` docs: add order history to changelog (15:40)
- **[outlook]** Sprint 47 retro @ Room Ada (14:30, 1h)
- **[outlook]** Sprint 47 review @ Room Ada / Teams (14:00, 1h)
- **[jira]** ACME-151: Flaky e2e: cart badge count after login [Done] (13:15)
```

## Sources in detail

| Source       | What it collects                                                | Platforms             | Multiple connections | Cached on disk |
| ------------ | --------------------------------------------------------------- | --------------------- | -------------------- | -------------- |
| **Git**      | Commits (local and WSL on Windows) and local stashes            | Windows, macOS, Linux | Yes                  | No             |
| **GitLab**   | Merge requests, pushes, comments, and reviews                   | Windows, macOS, Linux | Yes                  | Yes            |
| **GitHub**   | Pull requests, reviews, issues, comments, commits, and releases | Windows, macOS, Linux | Yes                  | Yes            |
| **Jira**     | Issues assigned to or reported by you (Jira Cloud, Data Center) | Windows, macOS, Linux | Yes                  | Yes            |
| **Outlook**  | Calendar meetings from the running Outlook desktop app          | Windows, macOS        | No                   | No             |
| **Calendar** | Events from `https://`/`webcal://` ICS feeds or `.ics` files    | Windows, macOS, Linux | Yes                  | No             |
| **System**   | Boot, shutdown, and (macOS) sleep/wake sessions                 | Windows, macOS        | No                   | No             |
| **Figma**    | Versions, edit checkpoints, comments, and replies               | Windows, macOS, Linux | Yes                  | Yes            |

Each source below lists its entry types, Timeline subtitle line, detail panel fields (empty fields are omitted), and configuration keys.

### Git

<table>
<tr>
<td width="56%" valign="top">

- **Entries:** One per commit authored with any of your emails across all refs (a stash's own commits are not history, the commit the newest stash was made on is; a commit only an older stash was made on, with its branch deleted, is not shown), matched case-insensitively against every `user.email` found across your configured Git connections (local configs and WSL global configs). Commits are filtered by author time, walking 30 days of committer history before the range so rebased commits are not missed. Worktrees and duplicate clones are deduplicated by commit hash.
- **Stashes:** One per live stash (`git stash list`) on local disks, dated when it was stashed and matched by author like commits, titled by its subject as git shows it. Git keeps a stash until it is popped or dropped and records nothing of an apply, pop or drop, so a stash shows only while it exists and there is no "unstashed" entry. WSL connections show commits only.
- **Timeline line:** repository · branch (`HEAD` commit only) · 7-character hash; for a stash, repository · `stash` · the commit it was made on
- **Detail panel:** Repository, Branch, Commit (full hash), Author, Message (plus a section for each attached code host); for a stash, Repository, Stash, Made on commit, Author
- **Integration:** Library-backed (`gix`, in-process) on local disks; runs `git` inside the distribution (`wsl.exe -d <distro>`) for WSL connections on Windows.
- **Permissions & limits:** No token needed. Requires read access to the configured folders (on macOS, Files & Folders permission for protected folders), `git` installed inside any WSL distribution, and at least one configured `user.email` to match your commits. Recursive scans skip dependency, build, and cache folders (`node_modules`, `target`, `.cache`, etc.) and home system or media folders (`Library`, `Pictures`, etc.) unless configured directly. Commits whose committer time is more than 30 days before the range are only read if they sit at a ref tip.
- **Configuration:** Optional `dirs` list (folders with `.git` are read directly; other folders are scanned up to 4 levels deep; unset defaults to your home folder, or `~` in WSL; an empty list `[]` scans nothing) and optional `wsl` distribution name on Windows. When adding a Git source on Windows, **Add source** lists this computer and user WSL distributions (skipping Docker, Rancher, and Podman distributions).

- **macOS access:** When macOS refuses a local Git folder, a typed permission failure can offer **Open Files & Folders settings**. Allow Activity Log to read that folder, or choose a readable Git root, then choose **Check again**.

</td>
<td width="44%" valign="top"><img src="pics/source-git.png" alt="Detail panel of a Git commit"></td>
</tr>
</table>

### GitLab

<table>
<tr>
<td width="56%" valign="top">

- **Entries:** One per event in the GitLab event feed of the configured `user`. The title is the event's target title when available.
- **Timeline line:** The project path when available and a readable action such as **Commented on merge request !12**, **Pushed to main**, or **Pushed new branch feature-x**. For events without a target title, the action is shown as the title.
- **Detail panel:** Action, Title, Project, Target type, MR (`!iid`), Issue (`#iid`), Branch, Commits, File, Comment, Resolved. The panel links to a merge request or issue when Activity Log can build its URL on the configured GitLab origin.
- **Project details:** Activity Log looks up the current project path and URL after reading the day cache, starting with the most recent activity. It allows up to 20 project lookups and up to 5 seconds within the shared 20-second annotation deadline. Change stacks have a separate request allowance. A failed or skipped lookup leaves the event available.
- **Merge:** Push events (`pushedTo`, `pushedNew`) whose commit SHA matches a local Git commit fold into that commit's **git/lab** entry.
- **Stack:** When a merge request event's merge request is still open and part of a stack, its detail panel shows a **Stack** section: the branch it builds on, the open merge requests below it, and those built on it, each linked to its page on the configured GitLab server. Stacks are looked up fresh on every collection (never cached, up to 50 requests within the shared 20-second annotation deadline; capped at 12 changes per direction and 30 members), which can delay settling by up to about 22 seconds on a slow server. Without merge request read access, entries still show without stacks and **Settings → Logs** says why.
- **Token & permissions:** Needs a personal access token with `read_api` (or `api`) scope. **Create token** beside the token field opens your GitLab instance, including its context path; choose **Legacy token** if offered and select `read_api` if the form leaves it unset. [GitLab personal access tokens](https://docs.gitlab.com/user/profile/personal_access_tokens/)
- **Configuration:** `token` and `user` (required), and `url` (optional, `https://gitlab.com` when empty; set it for a self-hosted GitLab). The settings show the default in the empty field and nothing is written for it. Tokens are sent only to the configured origin, or to gitlab.com when `url` is empty (cross-origin redirects are rejected). Uses the [per-day cache](#per-day-cache).

</td>
<td width="44%" valign="top"><img src="pics/source-gitlab.png" alt="Detail panel of a GitLab merged event"></td>
</tr>
</table>

### GitHub

- **Entries:** Pull requests and issues you opened, reviews you submitted (with state), conversation comments on pull requests and issues, inline review comments from found reviews, pull request merges and PR or issue closes attributed to you (from GitHub's involvement and review searches), default-branch commits, and published releases and prereleases attributed to you in repositories with commit contributions in the requested window.
- **Timeline line:** Repository and a readable action such as **Opened pull request #12**, **Merged pull request #12**, **Closed issue #5**, **Reviewed pull request #12 (approved)**, or **Commented on src/main.rs in pull request #12**. Commits show the repository, branch (`Committed to main`), and 7-character SHA. Releases show the repository and tag, such as **Published release v1.2.0**.
- **Detail panel:** Action, Repository, and PR (`#number`), Issue (`#number`), Commit (full SHA), or release Tag, plus File for inline review comments and trimmed plain-text Comment body when present. Links to the item, commit, or release when GitHub returns a URL on the configured web origin.
- **Merge:** Default-branch commits (`committed`) whose full SHA matches a local Git commit fold into that commit's local Git entry (alongside any matching GitLab push).
- **Stack:** Open pull requests (opened, reviewed, commented on, or closed and later reopened) show a **Stack** section when part of a stack; merged pull requests skip stack lookup. Activity Log reads native GitHub stacks first and falls back to walking open pull requests between branches when native membership is unavailable or unsupported. Stacks are looked up fresh on every collection (never cached, up to 50 requests and 20 seconds; capped at 12 changes per direction and 30 members), which can delay settling by up to about 22 seconds on a slow server.
- **Token & permissions:** **Create fine-grained token** beside the token field opens your GitHub site with 365 days and read-only **Metadata**, **Pull requests**, **Issues**, and **Contents** prefilled. Choose one owner and the repositories to include, and follow any approval, SSO, or shorter lifetime your organization requires. Commit history and releases require **Contents**. [Create a fine-grained token on GitHub.com](https://github.com/settings/personal-access-tokens/new?name=Activity+Log&description=Read+activity+for+Activity+Log&metadata=read&pull_requests=read&issues=read&contents=read&expires_in=365) If you need a **classic token**, grant `repo` (Activity Log makes read-only requests) and authorize it for SSO if required. [Authorize a classic token for SSO](https://docs.github.com/en/authentication/authenticating-with-single-sign-on/authorizing-a-personal-access-token-for-use-with-single-sign-on)
- **Configuration:** `token` (required, one connection per account) and `url` (optional, `https://github.com` when empty). Add **GitHub** in the desktop app or run `activity-log sources add github`, where Enter keeps the default. For another site, use `https://<tenant>.ghe.com` or your GitHub Enterprise Server web URL (without `/api/v3` or `/api/graphql`). Activity Log derives and pins the API endpoints and seals the token for the web origin ([ADR 0007](docs/adr/0007-github-api-origin.md)). Uses the [per-day cache](#per-day-cache).
- **Limits:** Commits cover default-branch history only and use the commit date; a repository may be omitted when GitHub assigns its contribution to an author date outside the requested range. Inline review comments use their review's submission time, while conversation comments use their creation time. Merge and close searches miss actions outside GitHub's involvement and review qualifiers, allow up to 24 search requests and 24 close-timeline continuations per 364-day window (warning when limits are reached), and refreshing a settled day after its TTL can drop an earlier close if the item was later re-closed. Settled GitHub days stay fresh for 30 days, so repositories you grant access to later appear as cached days are re-fetched.
- **Release coverage:** GitHub attributes releases by author. A release-only repository can be missed when you have no commit contribution there in the window. A draft created before the window can be missed if it is published in the window but falls beyond the scanned pages. The scan warns when it reaches a request or page cap.

### Jira

<table>
<tr>
<td width="56%" valign="top">

- **Entries:** Issues assigned to or reported by you on **Jira Cloud** (REST API v3) or **Jira Data Center** (REST API v2).
  - `issueCreated`: issue created in the date range.
  - `statusChanged`: one entry per status transition in the date range.
  - `issueUpdated`: latest update falls in the date range and is not creation or a status change.
- **Timeline line:** issue type · status
- **Detail panel:** Event, Key, Title, Status, Issue type, From status, To status
- **Cloud or Data Center:** a Jira Cloud connection takes your site's address (`https://<site>.atlassian.net`, which the empty field suggests), your **Atlassian Email** and an API token. For Jira Data Center, leave the email empty and give a personal access token instead: without an email the connection is Data Center. A site on `*.atlassian.net` without an email is reported as needing one before anything is sent. Cloud and Data Center connections can run side by side, so during a move to Cloud add a second Jira connection instead of editing the old one: editing its address or email makes it another account, and its Data Center entries stop showing.
- **Token & permissions (Cloud):** Needs your Atlassian account email and a classic API token (Basic authentication), sent only to the site's own address over `https` with certificate checks on. **Create token** opens [Atlassian's API tokens page](https://id.atlassian.com/manage-profile/security/api-tokens)—choose **Create API token**, not the one with scopes: scoped tokens and service accounts work only through Atlassian's `api.atlassian.com` gateway, which is not supported yet.
- **Token & permissions (Data Center):** Needs a Personal Access Token (Bearer authentication); the token uses your Jira account permissions. **Create token** opens your Jira profile, including the installed context path—choose **Personal access tokens → Create token**. [Jira Data Center personal access tokens](https://confluence.atlassian.com/enterprise/using-personal-access-tokens-1026032365.html)
- **Configuration:** `url` (required; every site has its own address, so it has no default), `email` (your Atlassian account email on Cloud; leave it empty for Data Center), `token` (required: an API token on Cloud, a personal access token on Data Center), and `insecure` (optional, a switch in the settings, off by default, to accept self-signed certificates; Data Center only). Uses the [per-day cache](#per-day-cache).
- **Limits:** Jira must identify the token's account on startup: Data Center by its account `key` (an anonymous reply reports a credential refusal), Cloud by its `accountId`. Each Cloud search page must name the same account (`X-AAccountId`); a page that names none fails the collection, and one that names another account counts as a change of account. Search responses must include an `issues` list ([Jira Data Center REST response headers](https://developer.atlassian.com/server/jira/platform/about-the-jira-server-rest-apis/#special-request-and-response-headers)). A Cloud search reads at most 200 pages of 50 issues. Status changes outside Jira's embedded changelog page are omitted with a warning, and `issueUpdated` reflects only an issue's latest non-status update.

</td>
<td width="44%" valign="top"><img src="pics/source-jira.png" alt="Detail panel of a Jira status change"></td>
</tr>
</table>

### Outlook

<table>
<tr>
<td width="56%" valign="top">

- **Entries:** Events from Outlook's default calendar overlapping the date range. Meetings without a title display as `(No title)`.
- **Timeline line:** duration · location · role (`organizer` or `attendee`) · `org:` organizer (when you are not the organizer)
- **Detail panel:** Title, Duration, Status (busy status), Location, Organizer, Role, **Join meeting** button for online meetings, and Description
- **Integration:** Native provider integration (COM on Windows classic Outlook and AppleScript via `osascript` on macOS). Calendar collection runs only while Outlook is running.
- **Permissions & limits:** Windows and macOS only; no token required. On macOS, requires Automation permission for Microsoft Outlook and a signed-in Exchange account. On Windows, classic Outlook is required (the new Outlook has no COM API), Outlook and Activity Log must run at the same privilege level (not elevated), and collection stops at 10,000 events. If you use the new Outlook, publish your calendar and add it as a [Calendar](#calendar) source instead.
- **Configuration:** None (`[[outlook]]`, single connection).
- **Recovery:** If macOS denies Automation, open Automation settings from the source card and allow Activity Log to control Outlook. If Outlook is stopped, **Open Outlook** opens it on request. Once Outlook is ready, choose **Check again**. On Windows, open classic Outlook from Start, then choose **Check again**.

</td>
<td width="44%" valign="top"><img src="pics/source-outlook.png" alt="Detail panel of an Outlook meeting"></td>
</tr>
</table>

### Calendar

<table>
<tr>
<td width="56%" valign="top">

- **Entries:** Non-cancelled, non-all-day events from an ICS feed overlapping the date range, with recurring series expanded (including moved and cancelled occurrences). Meetings without a title display as `(No title)`.
- **Timeline line:** duration · location · `org:` organizer
- **Detail panel:** Title, Duration, Status (busy status), Location, Organizer, **Join meeting** button (Teams, Zoom, Google Meet, Webex, or calendar conference properties, `https://` only), and formatted Description (capped at 4,000 characters; unwraps Outlook Safe Links, trims Teams dial-in blocks, drops tracking pixels and `cid:` attachments, and opens links in your browser).
- **Permissions & limits:** No separate token—a published `https://` or `webcal://` ICS link grants read access, so plain `http://` and HTTPS-to-HTTP redirects are refused and the link is sealed as a secret. Local `.ics` files need read access on disk. Recurring expansion is capped at 50,000 occurrences per series and 200,000 per feed (with a warning). Floating times and unknown time zones use the machine's local time zone (unknown `TZID`s log a warning). Feeds are not cached on disk.
- **Configuration:** `ics_url` (required): an `https://` or `webcal://` URL (fetched over HTTPS), or an absolute path / `file://` URL to a local `.ics` file. Diagnostics report only the host and safe HTTP status, never the link. **Where do I find my calendar link?** beside the field gives steps for Microsoft 365, Outlook.com, Google Calendar, iCloud, and Fastmail. If a remote feed returns a non-busy HTTP 401, 403, or 404, Settings shows recovery steps to replace it. Share calendar links only with apps you trust; anyone with a published link can read the details you published.

</td>
<td width="44%" valign="top"><img src="pics/source-calendar.png" alt="Detail panel of a Calendar meeting"></td>
</tr>
</table>

### System

<table>
<tr>
<td width="56%" valign="top">

- **Entries on Windows:** Event Log events `6005` (`boot`), `6006` (`shutdown`), and `6008` (`unexpected_shutdown`).
- **Entries on macOS:** Reboot and shutdown records from `last` (`boot`, `shutdown`), plus user-visible sleep and wake events from `pmset -g log` (`sleep`, `wake`, excluding dark wakes and maintenance cycles; macOS retains roughly a week of power logs). Commands run in the C locale so parsing works in any system language.
- **Timeline line:** event type
- **Detail panel:** Event type, Label
- **Configuration:** None (`[[system]]`)

</td>
<td width="44%" valign="top"><img src="pics/source-system.png" alt="Detail panel of a System boot event"></td>
</tr>
</table>

### Figma

- **Entries:** Named versions, unlabeled edit checkpoints, comments, and replies credited to your Figma account.
- **Timeline line:** `Saved version “…”`, `Edited`, `Commented`, or `Replied`.
- **Detail panel:** File and Kind, plus Version and Description for named versions, Comment for comments and replies, and Resolved for top-level comments. **Open in Figma** opens the file or the comment's node (for replies, the root comment's node) when available.
- **Token & permissions:** Choose **Settings → Add source → Figma** or run `activity-log sources add figma`. **Create token** opens Figma settings—under **Security**, generate a personal access token with `current_user:read`, `file_versions:read`, `file_comments:read`, and `file_metadata:read`. Add `folders:read` to use `teams`. Figma limits token expiry to 90 days; replace the saved token when it expires. [Create a Figma personal access token](https://developers.figma.com/docs/rest-api/personal-access-tokens/) · [Figma folder endpoints](https://developers.figma.com/docs/rest-api/folders-endpoints/) · [Figma token expiry](https://developers.figma.com/docs/rest-api/changelog/#april-28-2025)
- **Configuration:** `token` (required), optional `files` list (Figma file or branch links or keys), and optional `teams` list (team links or numeric team IDs from your own Figma organization). On macOS and Windows, Activity Log also discovers files in open Figma desktop tabs for the same account. Add a file link or team, or open a file in the Figma desktop app to start collecting. Uses the [per-day cache](#per-day-cache).
- **Discovery & limits:** Figma provides no API to list your teams, and drafts belong to no team, so drafts require `files` or desktop tabs. A private file book beside the day cache remembers tab- and team-discovered files after tabs close and prunes entries after 60 days without a sighting or contribution. Runs fetching today or yesterday in UTC reuse a team's complete folder tree for 24 hours and list each folder's files once; older-only runs use remembered sightings and discover only teams missing a saved tree. Team sightings select a file when its saved modification is at or after the fetched range's start, so a past-only run can miss newly changed files until a recent run lists its folder again, and a comment on an otherwise untouched team file may be missed (add it to `files` to read it on every fetched range). Removing a team stops its sightings immediately; a tab-discovered file stays eligible under the tab rule even if also listed in a team. A newly discovered file can take up to 7 days to appear on older cached days. If the token cannot read an item in `files` or `teams`, collection fails and names that item's position; lost discovered files are skipped with a warning and retried at most daily or when their tab reappears.
- **Request costs:** Each file read uses one metadata request and one comments request per fetched range, plus one version-history request per page unless fresh metadata shows the file's last modification predates the range. Discovering a team uses one request for its top-level folders and one for each folder's subfolders; refreshing its file list uses one request per folder. Folder and file listings, comments, and version history count toward Figma's Tier 2 limits (up to five requests per minute on a View or Collab seat). [Figma rate limits](https://developers.figma.com/docs/rest-api/rate-limits/)

## Configuration

### Config file

The desktop app, API server, and CLI share one TOML file: `activity-log/config.toml` inside the OS config directory (`%APPDATA%` on Windows, `~/Library/Application Support` on macOS, `$XDG_CONFIG_HOME` or `~/.config` on Linux). Override it with `ACTIVITY_LOG_CONFIG` or `--config <path>` (CLI and API server). Run `activity-log config path` to print the active path.

Each connection is a TOML array-of-tables entry under its kind, using lowercase field names without the kind prefix:

```toml
[[gitlab]]
label = "Work GitLab"
url = "https://gitlab.example.org"
token = { sealed = "v1:os:9b2e41c0:5d7a10ef:…" }
user = "alex"

[[gitlab]]
name = "oss"
label = "Open source"
url = "https://oss.example.org"
token = "glpat-example-oss"
user = "alex"

[[github]]
label = "GitHub"
url = "https://github.com"
token = "github_pat_example"

[[jira]]
label = "Jira Cloud"
url = "https://example.atlassian.net"
email = "alex@example.com"
token = "atlassian-api-token-example"

[[jira]]
label = "Jira Data Center"
url = "https://jira.example.org"
token = "pat-example"

[[git]]
label = "This computer"
dirs = ["~/Projects"]

[[git]]
label = "WSL · NixOS"
wsl = "NixOS"
dirs = ["~", "/srv/tools"]

[[calendar]]
label = "Team"
ics_url = "https://calendar.example.org/team/calendar.ics"

[[outlook]]

[[system]]

[[figma]]
label = "Design"
token = "figd_example"
files = ["https://www.figma.com/design/ExampleFile/Checkout", "ExampleBranch"]
teams = ["https://www.figma.com/files/team/100001/Design"]
```

Key rules:

- **Explicit sources only:** `config.toml` is the only list of sources. A missing or empty file means no sources; environment variables never configure a source.
- **Connection names and labels:** A connection's ID is `<kind>/<name>` (for example `gitlab/oss`). When `name` is omitted, it is slugged from `label` (`Work GitLab` → `work-gitlab`) and stays fixed if you later rename the label. Duplicate names are numbered (`work-2`) with a warning.
- **Private writes and locking:** Because `config.toml` holds tokens, Activity Log writes it atomically through a verified owner-only staging folder under a `config.toml.lock` lock (macOS, Linux, and Windows). Unprotectable locations (FAT, exFAT, network shares, or folders writable by other accounts) are refused before writing.
- **Live reload:** The desktop app and API server check `config.toml` every 2 seconds (the API also checks before answering collection or provider requests) and install edits once stable for 0.2 seconds. Parse errors log only the line and column—never the file contents—and keep the last valid configuration running.

### Secrets

Tokens and secret links (GitLab, GitHub, Jira, and Figma tokens, and a calendar's ICS address) are stored in `config.toml` sealed, as `token = { sealed = "v1:…" }`, with one key that lives in the OS keychain (macOS Keychain, Windows Credential Manager, a Secret Service such as GNOME Keyring or KWallet on Linux). A copy of `config.toml` (a backup, a dotfiles repository, a paste into an issue) gives away no token.

- **Where the key lives:** the desktop app keeps it only in the keychain; without one it cannot save a token and says how to set one up. The CLI uses the keychain too, and where there is none (a headless Linux, a CI runner, Docker) a key file, `activity-log/secret.key` in the local data directory, saying so once. `ACTIVITY_LOG_SECRET_STORE=file` forces the key file (over SSH on a Mac, where the keychain cannot ask), `=os` forbids it. The API server never saves tokens. The settings show where the key lives when it is not the keychain.
- **Bound to the server:** a token opens only for the server address it was entered for (and a Jira token only with the same `insecure` setting; a Jira Cloud email is not part of it, so changing it keeps the token), so a file that points it elsewhere never sends it there. Changing the address in the settings or with `sources set` asks for the token again (outside a terminal, give it in the same call with `--secret -`), and a token is saved only once its connection has an address. An empty GitHub or GitLab URL is an address: the public server (github.com, gitlab.com), also for a token typed into `config.toml` by hand.
- **Typed by hand:** a token written into the file as plain text still works; it is sealed the next time a token is saved, or at the desktop app's start where the keychain needs no dialog. `config edit` seals a token typed there when it can, and otherwise saves it as typed, with a warning.
- **Don't sync `config.toml` between computers:** each computer has its own key, so a token entered on one cannot be opened on the other, and the settings ask for it again there. The same happens after the keychain is reset or the key file deleted: enter the tokens again.
- **On macOS** the keychain asks once whether Activity Log may use its key, after each update of the app (and for the CLI after each new build).

### Upgrading from 0.0.7

Activity Log 0.0.7 kept its sources in the desktop app's `settings.json` and in a `.env` for the CLI. The first start of the desktop app, or the first `activity-log` command that reads the sources, imports them once into `config.toml`: only on the default config path (not with `--config`, `ACTIVITY_LOG_CONFIG` or the dev profile), and only while no `config.toml` exists there (an empty one counts, so removing every source never brings them back).

- **What it reads:** the desktop app reads `settings.json`; the CLI reads it too, and the first `.env` up from its working directory, if your own account owns it and it sets one of 0.0.7's settings. When both set something, `settings.json` wins and the Logs name the other file. The process environment is never read: a `.env` setting that refers to a variable (`$VAR`, `${VAR}`) is left out. The old files are left as they are.
- **What it writes:** a GitLab and a Jira source where any of their settings were set, the local Git source (and on Windows one WSL Git source per distribution), Outlook and System where they run. Tokens are sealed as any other. A value today's settings refuse, or a token without its server's address, is left out and named in the Logs, never with its value; the desktop app offers to open the settings then.
- **When it waits:** settings that bring a token need the keychain. The desktop app asks it without a dialog as it starts; where it would need one, or there is no keychain, it imports nothing yet and its notice offers Import, which lets the keychain ask. The CLI asks as usual and falls back to its key file where there is no keychain. While the import waits, the first source you add gives it up, so the CLI refuses commands that change the settings until the import is done or you give it up with `activity-log config skip-import`.
- **Once:** `legacy-import.toml` beside `config.toml` records what was imported and left out. The API server never imports; it says to run `activity-log sources` once.

### Environment variables

These optional variables control file locations, API port, and cache TTL. Set them in the shell or service that starts Activity Log (for example `ACTIVITY_LOG_CACHE_DIR=/tmp/al-cache activity-log`); no part of Activity Log reads a `.env` file into its environment (the [one import from 0.0.7](#upgrading-from-007) reads a `.env` as data, once):

| Variable                       | Description                                                                                                                   | Default                                               |
| ------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| `ACTIVITY_LOG_CONFIG`          | Path to `config.toml`                                                                                                         | OS config directory                                   |
| `ACTIVITY_LOG_SECRET_STORE`    | Where the key to the secrets lives: `os` (the keychain only) or `file` (the key file, for SSH or CI); CLI and API server only | the keychain, else the key file                       |
| `ACTIVITY_LOG_SECRET_KEY_FILE` | Path of the key file (a Docker volume, tests)                                                                                 | `activity-log/secret.key` in the local data directory |
| `ACTIVITY_LOG_PROFILE`         | `dev` for the [dev profile](#dev-profile) (debug builds only; the development scripts set it)                                 | unset                                                 |
| `PORT`                         | Rocket API port (`pnpm dev` and `pnpm api:dev` set `3001`)                                                                    | `3000`                                                |
| `CACHE_TTL_MINUTES`            | Minutes that recent cached API days stay fresh                                                                                | `5`                                                   |
| `ACTIVITY_LOG_CACHE_DIR`       | Directory for per-day cache files                                                                                             | OS cache directory                                    |

### Per-day cache

GitLab, GitHub, Jira, and Figma results are cached on disk by UTC calendar day under `activity-log/cache` in the OS cache directory (`%LOCALAPPDATA%` on Windows, `~/Library/Caches` on macOS, `$XDG_CACHE_HOME` or `~/.cache` on Linux), or `ACTIVITY_LOG_CACHE_DIR`.

- **Minimal fetches:** Each collection serves fresh cached days and fetches only missing or stale days, newest first. Fresh days between two stale spans are not re-fetched. GitLab, GitHub, and Figma fetch up to **92 contiguous UTC days** at once and save each chunk as it finishes. Jira fetches each whole stale span because its API query has only a lower time bound.
- **Recent vs settled days:** A UTC day is **settled** once it was fetched at least **1 hour after that UTC day ended**; settled days stay fresh for **30 days** for GitHub and **7 days** for GitLab, Jira, and Figma. Any day fetched while still running or within 1 hour after it ended is **recent** and stays fresh for `CACHE_TTL_MINUTES` (default **5 minutes**). Days not refreshed for **60 days** are pruned.
- **Account-scoped and private:** Each cache file is keyed by connection settings and the authenticated principal from the startup check (Jira `/myself`, GitLab and GitHub `/user`, and Figma `/v1/me`), so switching tokens to another account never serves the previous account's cache. Connections without a verified identity—or with a query or fragment in their URL—run uncached (URLs containing a username or password are rejected). Cache files are owner-only; if the cache directory cannot enforce privacy, Activity Log collects uncached and logs a warning once.
- **Safe across processes:** The desktop app, API server, and CLI can share one cache directory. Each process fetches without holding a lock, then locks the file, merges only the days it fetched (keeping newer timestamps), and writes atomically.

## CLI

Run collections and manage `config.toml` without building the dashboard.

### Collecting activity

| Flag                | Description                                                                                             |
| ------------------- | ------------------------------------------------------------------------------------------------------- |
| `--range <preset>`  | `today`, `yesterday`, `week`, `lastweek`, `month`, or `lastmonth`                                       |
| `--since <date>`    | Start local day (`YYYY-MM-DD`); defaults to 30 days ago without `--range`                               |
| `--until <date>`    | End local day (`YYYY-MM-DD`); defaults to today without `--range`                                       |
| `--format <format>` | `json` (default) or `markdown`                                                                          |
| `--output <path>`   | Output file path (default: `logs/activity_log.json` or `.md`); `-` writes the export to standard output |
| `--config <path>`   | Config file path (overrides `ACTIVITY_LOG_CONFIG` and default location)                                 |

Dates are whole local days. `--range week` and `--range lastweek` start on Monday, as in the dashboard.

Each source gets one line: collected with its entry count, skipped when it has nothing to give on this machine (another OS, an app not installed or not running, no repositories), or failed. With `--output -` the export alone goes to standard output and every other line to standard error (in development run it as `pnpm -s cli:collect`, so pnpm's banner stays out of the export).

Exit status: 0 when every source was collected or skipped (not supported on this OS, not installed, not running, nothing to read); 1 when a source failed (timed out, not configured, credentials refused, token scope missing, calendar link unavailable, server busy, server unreachable, permission denied, check failed, collection failed, no key from the secure store), after the export of the others is written, or on any error, an invalid flag or value included.

```bash
activity-log --range week
activity-log --range lastmonth --format markdown --output reports/last-month.md
activity-log --since 2026-11-01 --until 2026-11-14
activity-log --range today --output - | jq '.entries | length'
```

### Managing sources

Identify a connection as `kind/name`, or by `name` alone when unique. Input is validated identically to the desktop app before saving.

```bash
activity-log sources                              # list connections, startup status, and web recovery links
activity-log sources add gitlab                   # prompt for url, token (hidden), user
activity-log sources add gitlab --label "Work"    # custom label
activity-log sources add git --wsl NixOS          # WSL Git connection on Windows
activity-log sources set gitlab/oss url https://oss.example.org
activity-log sources set gitlab/oss token         # prompt without echo
activity-log sources set gitlab/oss token -       # read it from standard input
activity-log sources set gitlab/oss url https://new.example.org --secret -   # a new address and its token at once
activity-log sources set git/this-computer dirs ~/Projects ~/work
activity-log sources unset git/this-computer dirs # restore default
activity-log sources rename gitlab/oss "Open source"
activity-log sources remove gitlab/oss
activity-log config path                          # print config.toml path
activity-log config edit                          # edit a private copy in $VISUAL / $EDITOR
activity-log config skip-import                   # give up importing 0.0.7's settings
```

## API

Start the Rocket HTTP API alone with `cargo run --release -p api` (default port `3000`, override with `PORT`). For development, `pnpm api:start` runs it on the dev profile, and `pnpm dev` alongside the Angular dev server (API on `3001`, dashboard on `3200` with `/api` proxied and SSE streaming preserved). The API is local and collection-only; configuration edits stay in the desktop app and CLI.

| Method & Route                  | Description                                                                                                                    |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `GET /api/events`               | Server-sent events (`text/event-stream`) pushing live host state; see below                                                    |
| `GET /api/runtime-state`        | Coherent `RuntimeState` pair (`activity` + `providers` with stamps); `activity.state` is `empty` before the first collection   |
| `GET /api/activity`             | Last collection log: `202` partial log (`meta.pending`), `200` complete log or `CollectionFailedResponse`, `503` if none yet   |
| `GET /api/providers`            | Per-connection startup status, typed `problem`, `recheckable`, and `degraded` state after a failed collection                  |
| `POST /api/collect`             | Body `{ "start", "end" }` (RFC 3339, `[start, end)`, max 10 years). Starts or joins a run; answers `202`/`200` `CollectAnswer` |
| `POST /api/connections/recheck` | Body `{ "source", "name" }`. Re-runs startup check and re-collects that kind; answers `200` `RecheckAnswer` (`404` if unknown) |
| `POST /api/export`              | Body `{ "format", "start", "end", "timeZone", "entries" }` (up to 64 MiB). Returns `{ "fileName", "content" }`                 |
| `GET /api/logs`                 | In-memory diagnostic log entries                                                                                               |
| `DELETE /api/logs`              | Clear in-memory diagnostic logs (`204`)                                                                                        |

### Live event stream (`GET /api/events`)

Clients follow collection progress and source changes through `GET /api/events` rather than polling:

- **Events:** Every frame is one line of compact JSON with no event ID and no replay:
  - `state`: full `RuntimeState` pair (`activity` + `providers`), sent first on connect, after every installed `config.toml` change, and whenever a startup check discovers a token now belongs to a different account.
  - `activity`: `{ "epoch", "authority", "revision", "state" }` as collection snapshots arrive or finish.
  - `providers`: `{ "epoch", "authority", "revision", "providers" }` as startup checks or collection failures update a source.
  - `ping`: `{ "epoch" }` sent every 15 seconds while idle.
- **Ordering stamps:** `epoch` identifies the server process, `authority` increments on config installs and account switches, and `revision` comes from one host-wide counter shared by both parts: each part carries the revision at which it last changed. A slow reader skips intermediate updates, never the latest state of either part.
- **Try it:** `curl -N http://localhost:3000/api/events`

### Error responses

Every API error returns `{ "kind", "error" }`, where `error` is human-readable and `kind` is one of the typed `BackendErrorKind` values (`noData`, `invalidRequest`, `notFound`, `alreadyExists`, `busy`, `conflict`, `noLocation`, `unprotectable`, `badConfig`, `tooLarge`, `secretStoreUnavailable`, `secretStoreRefused`, `internal`).

## Development

### Workspace layout

| Directory    | Role                                                                           |
| ------------ | ------------------------------------------------------------------------------ |
| `core/`      | Shared Rust models, collectors, per-day cache, merge logic, export, TS codegen |
| `api/`       | Rocket HTTP API over `core::runtime::Host`                                     |
| `cli/`       | Standalone `activity-log` CLI and `generate-ts` contract generator             |
| `desktop/`   | Tauri v2 shell exposing Rust commands and events to the Angular UI             |
| `dashboard/` | Angular frontend consuming generated DTOs from `dashboard/src/app/generated/`  |

Architecture rules and conventions live in [`AGENTS.md`](AGENTS.md); domain terminology lives in [`CONTEXT.md`](CONTEXT.md).

### Dev profile

The development scripts (`pnpm dev`, `pnpm desktop:dev`, `pnpm api:start`, `pnpm api:dev`, `pnpm cli:collect`) set `ACTIVITY_LOG_PROFILE=dev`, which gives a debug build its own files, so working on Activity Log never touches the installed app's:

| What          | Dev profile                                                                                      | Installed                  |
| ------------- | ------------------------------------------------------------------------------------------------ | -------------------------- |
| Settings      | `activity-log-dev/config.toml` in the OS config directory                                        | `activity-log/config.toml` |
| Per-day cache | `activity-log-dev/cache` in the OS cache directory                                               | `activity-log/cache`       |
| Secrets       | always a key file, `activity-log-dev/secret.key` in the local data directory, never the keychain | the OS keychain            |

Each process says once which profile it uses (`Using the dev profile: …`), and the desktop's window title ends in `(dev)`. `--config` and `ACTIVITY_LOG_CONFIG` still choose the settings file; secrets stay in the dev key file. Release builds ignore the variable (and say so), and a debug build refuses any value but `dev`. The test scripts do not set it.

To work with your real connections, copy the installed `config.toml` into `activity-log-dev/`. Tokens the installed app sealed with the keychain do not open in the dev profile, deliberately: enter them again there (`activity-log sources set gitlab/work token`).

### Verification

[Set up Chromium for the layout tests](#chromium-for-layout-tests). Run the repository verification gate before considering any change complete.

```bash
pnpm verify
```

Run any group below on its own to narrow down a failure. Verification needs Python 3.11 or later and git-cliff. Both come with `nix develop`.

| Command                 | Checks                                                                                                                    |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `pnpm verify:preflight` | Workflow pins and verification rules, generated TypeScript drift, rustfmt, Prettier, workspace versions and release tests |
| `pnpm verify:backend`   | Workspace Clippy with warnings denied, then Rust tests excluding the desktop                                              |
| `pnpm verify:desktop`   | Desktop crate tests                                                                                                       |
| `pnpm verify:dashboard` | ESLint and Node tests, TypeScript, unit tests, Chromium layout tests and a production build of the checked-in files       |

After preflight, `pnpm verify` runs the dashboard alongside the backend followed by the desktop. The Rust checks share one Cargo target directory, so they run in sequence. Either chain can fail verification. Ctrl+C stops both chains and reports an interrupted run.

All-target Clippy enables test features such as `core/test-support`. A second pass checks libraries and binaries with production dependencies so test-only APIs cannot slip into application code. Both passes use the development profile with debug assertions. Run `pnpm rust:check` for a standalone compiler check.

Verification builds only the production dashboard and never regenerates the checked-in contract. Run `pnpm dashboard:build:checked` for that build alone or `pnpm dashboard:build` to regenerate the contract and build the development configuration.

Linux CI runs on every pull request, push to `main` and manual dispatch. Preflight gates three parallel jobs in separate checkouts. The Linux `check` job requires all four groups to pass, including the backend job's isolated Secret Service tests. A new push to a PR cancels its previous run.

Run `pnpm workflows:check` to check workflow pins, verification and release dependencies. When updating an action, verify the upstream release tag and use its full commit hash with a same-line `# vX.Y.Z` comment. For annotated tags, use the peeled commit. Update all references to that repository together. The check validates the format and consistency offline. It cannot establish the provenance of a new commit.

When updating Rust, check that the locked rust-overlay provides the release for both Nix shells. Compare `rustc -Vv`, `cargo -V`, `rustfmt --version` and `cargo clippy -V` with the CI logs on Linux, macOS and Windows.

For Windows-specific backend coverage from macOS or Linux:

```bash
pnpm core:test:windows                        # host-runnable Windows logic tests
nix develop .#windows -c pnpm win:check       # full Windows target Clippy check
```

The Windows VM image provisions stable Rust. After syncing the repository, run `rustup toolchain install` in `C:\vagrant` inside the VM to install the pinned toolchain for its native architecture. The Windows Nix shell adds the `x86_64-pc-windows-msvc` cross target.

See [`docs/testing-windows-on-mac.md`](docs/testing-windows-on-mac.md) for the full Windows testing workflow.

Windows and macOS run on the prepared commit inside Release and by hand on a branch. Use `gh workflow run windows.yml --ref <branch>` or `gh workflow run macos.yml --ref <branch>`. A newer manual run of the same workflow on that branch cancels its predecessor. Release runs are separate. Both systems check the whole workspace and exercise the real credential store. macOS compiles the Keychain tests before creating a temporary keychain and runs them without dialogs under a two-minute timeout.

#### Chromium for layout tests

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

#### Desktop content security policy

Tauri serves the packaged dashboard with a default-deny Content Security Policy (CSP). It permits bundled scripts, styles, fonts and images, and limits connections to Tauri IPC. Tauri hashes the inline startup scripts and replaces the `ngCspNonce` placeholder on `app-root` so Angular can add component styles. Desktop development loads Angular's `devUrl` without the packaged policy. The same meeting image rules apply in both modes.

Before adopting a policy or transport change, test the exact candidate packages offline with isolated profiles and synthetic data on Linux WebKitGTK, macOS WKWebView and Windows WebView2. Record the effective response policy and console output from startup through reload on each platform.

- Check that the hashes cover both inline scripts, each Angular `<style>` element has a permitted nonce, and the root nonce changes on reload. Verify the splash, themes, overlays, icons, fonts, keyboard navigation and deep links.
- Exercise settings, export, events and updater state. Confirm IPC requests use `ipc://localhost` on Linux and macOS and `http://ipc.localhost` on Windows. Reject any `IPC custom protocol failed` warning. Tauri can retry via `postMessage` and make a blocked command appear to work.
- Verify that an unauthorized connection, script and frame are blocked. Only these deliberate probes may cause CSP violations. Check that viewing a meeting makes no remote image request and that only explicit activation hands an eligible URL to the browser. Repeat the image check and verify hot reload in desktop development.

Block shipment if evidence is missing, a check fails or an exception is unexplained. Keep the last verified build until the fix passes on all three platforms.

### Common tasks

```bash
pnpm types:generate                           # regenerate dashboard/src/app/generated/ from Rust
pnpm types:check                              # verify generated TypeScript matches Rust
ACTIVITY_LOG_DEVTOOLS=1 pnpm desktop:dev      # desktop dev build with web inspector open
pnpm desktop:build                            # build desktop bundle for the current OS
nix develop .#windows -c pnpm desktop:build:windows  # cross-build Windows NSIS installer
pnpm --dir dashboard exec tauri icon src/favicon.svg -o ../desktop/icons  # regenerate app icons
```

The Windows installer is one click: a small window installs Activity Log for the current user into `%LOCALAPPDATA%\Activity Log` (or the folder `/D=` names), then opens it. It asks only when needed (Activity Log is open; a newer version is installed, which it refuses), and the uninstaller asks whether to also delete your settings and cached activity. Its window and pages are `desktop/installer/one-click.nsh`, on our copy of Tauri's NSIS template (`desktop/installer/installer.nsi`, with our changes between `; >>> activity-log` markers). `pnpm desktop:build:windows` and the Windows CI build first check that the template copy is the installed Tauri CLI's. When a Tauri update changes the bundler, merge its template:

```bash
nix develop -c desktop/installer/template.sh check          # is the copy the CLI's version?
desktop/installer/template.sh diff                         # our changes against upstream
desktop/installer/template.sh merge <tauri-bundler version>  # three-way merge of upstream's changes
```

On Windows, Tauri CLI 2.13 looks for `makensis.exe` in `NSIS_PATH` or `PATH` before downloading NSIS. `NSIS_PATH` points to the directory containing the compiler.

After changing the app icon, redraw the installer's icon (a frame for the logo at each display scale) and commit what the script writes:

```bash
nix shell --inputs-from . nixpkgs#python3 nixpkgs#imagemagick -c python3 desktop/installer/generate-images.py
```

### Releases

From a checkout with tags, use `nix develop -c pnpm release:preview` to see the proposed version and unreleased changes. `nix develop -c pnpm release:changelog` regenerates `CHANGELOG.md` locally. Both use git-cliff and run offline by default. Set both `GITHUB_REPO` (`owner/repo`) and `GITHUB_TOKEN` to include GitHub data. Once `CHANGELOG.md` contains GitHub data, `release:changelog` requires both variables to preserve it.

Run **Actions → Release → Run workflow** on `main` after Linux CI passes for its current head on a push or manual Linux run. The release uses the Cargo workspace version if it is newer than the latest tag. Otherwise, git-cliff bumps the previous tag from Conventional Commits. This makes the first packaged release `v1.0.0`, matching the Windows test installer. An override takes plain `X.Y.Z`. It must be newer than every release tag and at least as high as the Cargo version. It can equal the Cargo version while that version has no tag.

Release checks the dispatched commit and the prepared commit's parent. Only the workspace version, local versions in `Cargo.lock` and `CHANGELOG.md` may change. The three desktop builds and both native checks verify the prepared SHA before running. All must pass before signing, including on dry runs. The builds use `desktop/tauri.release.conf.json` to produce the update files. Windows also installs the latest published setup when available, writes markers and a test credential, runs the new setup with `/P /UPDATE` and checks that the markers, credential and install folder survived (`scripts/release_windows_data.ps1`).

Release stages the Windows x64 setup, macOS arm64 DMG and app archive, and Linux x64 AppImage, DEB and RPM. It signs five updates and freezes the six unchanged files plus `latest.json` as `release-assets-<run ID>-<attempt>`. A separate runner checks this candidate. Downloads use the producer's artifact ID and verify the raw archive digest. The staging and assembly job summaries list the producer attempt, prepared SHA, artifact ID, archive digest and file hashes. A partial rerun may reuse successful jobs from earlier attempts of the same run only when their original records still match. A missing record or expired artifact stops the run.

- Use `dry_run` to stop after verification and ref checks. **A dry run on main uses the production key.** A dry run on another branch uses a disposable key. Only dry runs are allowed off main.
- Use `draft` to edit the git-cliff notes before publishing from Releases. Release uses GitHub metadata for contributor names, pull requests, new contributors and tag comparisons. Edit only the notes. Before publishing manually, recheck the tag, target and all seven asset hashes against the verified candidate.
- Use **Actions → Desktop Build (All OS)** for branch installers including the macOS app, without update files, the Windows data check or the update checker. Run **Windows** or **macOS** by hand for the native checks.

Only `publish` requests write access. It rechecks the prepared commit and all seven hashes, pushes the commit and annotated tag atomically with ref leases, then creates or resumes a draft. The tag records the candidate ID and a hash of the verification inputs. Release checks remote sizes and digests before and after publication and downloads assets to hash them if a digest is missing. It never replaces existing assets. Apps see the update only after publication.

If a push, upload or publication reply is lost, rerun **only the failed publish job** in the same run with the original verified candidate. It uploads missing files and checks existing ones. If main advanced before the push, start from its new green head.

An interrupted upload can leave a draft asset in a state other than `uploaded`, such as `starter`. Publication stops and retries will keep failing while it remains. The workflow never deletes assets.

1. Pause other writers. Confirm the release is still a draft and match its target, annotated tag, candidate ID and record hash to the original verified run. Compare completed assets with the candidate's sizes and SHA-256 hashes.
2. Check the failed upload against the asset ID, name, state, size and timestamps. An authorized operator who confirms that the failed upload left an empty placeholder can remove just that placeholder by ID after rechecking the draft status. Never delete published or unverified assets.
3. Rerun only the failed publish job with the same verified candidate. If anything is uncertain or mismatched, keep publication suspended, preserve the last verified release and investigate. If the tag exists and the candidate is lost or recovery is unsafe, use a higher version after review. Never move or reuse the tag.

Before enabling releases, review who can write drafts, tags, main and workflows. Keep other writers out during publication. A draft can change between the last check and publication. Immutable releases protect assets only after publication. The workflow token is the default and its push skips CI. The optional `RELEASE_PAT` is referenced only in the final production publication step and its push triggers CI. A repository secret can also be requested by other workflows, including modified branch workflows. Review that exposure and any required ruleset bypass separately before authorizing a token.

#### Update signing

The app trusts the one public key in `desktop/tauri.conf.json` at `plugins.updater.pubkey`. Its SHA-256 is pinned in `scripts/release_assets.py`. Each signature covers a file and binds the release version. The manual macOS arm64 DMG is excluded. Staging checks filenames and format markers, queries DEB and RPM metadata, and checks the macOS app's version, identifier and arm64 executable. These checks cannot prove the contents of an installer are safe.

- Restrict the `release` environment to the exact `main` branch and require independent approval. Keep `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` there alone. Confirm these controls separately before any run. GitHub can create a missing environment without protections. Review the workflow revision, dispatch SHA, native results and staged hashes before approval, including on reruns. Decline old workflow revisions.
- Only `sign-main` uses that environment. Its final step receives both secrets. Neither signer checks out the project or runs build code. Both use the image's Python and Node 24 and extract four pinned files from the Tauri 2.13.0 CLI and Linux x64 GNU npm packages. For an upgrade, independently verify both npm publication and Sigstore provenance against the reviewed Tauri source and publishing workflow, then review both archive SHA-512 pins and all four member SHA-256 pins together.
- The unsigned `latest.json` holds the version, this release's changelog section when present, and one URL and signature per target. The five targets are `windows-x86_64-nsis`, `darwin-aarch64-app`, `linux-x86_64-appimage`, `linux-x86_64-deb` and `linux-x86_64-rpm`. A separate job without keys or write access runs `check-update-files` against the frozen files and the pinned public key or disposable public key. Checker output stays separate and cannot select the publication candidate.

To make the signing key, run this in a folder outside the checkout, and give it a password when asked:

```bash
pnpm --dir <checkout>/desktop exec tauri signer generate -w updater.key
```

1. Put the contents of `updater.key.pub` into `plugins.updater.pubkey` and review the matching SHA-256 pin of that exact string.
2. Put the contents of `updater.key` and the password into the `release` environment's secrets.
3. Keep `updater.key` and its password in a password manager. Then delete `updater.key` and `updater.key.pub`; the public key stays in `desktop/tauri.conf.json`.

There is one key, and an installed app trusts only the key it was built with. If the private key or its password is lost, or the key is changed, installed apps can't take any later update: everyone installs the next release by hand once, and it updates itself from then on. If the key leaks, make a new key, release with it, and tell people to install that release by hand. A leaked key alone delivers nothing: apps read `latest.json` only from this repository's GitHub Releases. Report a leak as [SECURITY.md](SECURITY.md) describes.

## Coming next

These items are in progress or planned and are not yet part of the current build:

- Additional sources: Microsoft Teams, Confluence, Miro, and Odoo

## Contributing

Bug reports and focused pull requests are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems privately as [SECURITY.md](SECURITY.md) describes.

## License

Activity Log is released under the [MIT License](LICENSE).
