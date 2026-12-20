# Dashboard

Use the same Angular views in the [desktop app](../desktop/README.md) or a browser.
Jump to [views](#four-views), [filtering](#filtering-source-chips-and-entry-details),
[Settings](#multiple-connections-startup-checks-and-settings), [links](#links-and-history),
[shortcuts](#keyboard-shortcuts) or [export](#export). Screenshots use demo data.

## Open in a browser

After [setup](../CONTRIBUTING.md#setup), run these from the repository root. On a fresh
[dev profile](../CONTRIBUTING.md#dev-profile), the first command adds a Git source. At the
`dirs` prompt, specify the full path of a small repository. Skip this step if configured.

```bash
pnpm cli:collect sources add git
pnpm dev
```

Open [localhost:3200](http://localhost:3200). Angular proxies `/api` to the [local API](../api/README.md)
on port 3001, including its live event stream. If running the servers separately, start `pnpm api:dev`
and `pnpm dashboard:dev` in separate terminals. The browser shows connection settings read-only.
Use the CLI with the same profile to make changes.

By default the host collects the last 30 days. Change the range in the header to collect again.
Typed dates are day-first (`03/05/2026` means 3 May).

**Collect** and its shortcuts reuse fresh cached days. Choose **Refresh** to fetch the entire
visible range again, including those days. This can restore activity after you regain access.
The dashboard warns when results have known gaps. See the [cache and retry rules](../core/README.md#per-day-cache).

## Four views

Switch between **Timeline** (newest day first), **Day**, **Work week** (Monday–Friday), and **Week** (Monday–Sunday). The three calendar views provide previous, Today, and next controls plus vertical zoom.

- **Meeting time:** Calendar views sum Outlook and Calendar meeting durations per local day and per shown week. Overlapping meetings count once, overnight meetings split across both days, and only visible sources are counted. Busy, working-elsewhere, and unspecified meetings count as busy; tentative time appears separately (`5h 30m · +1h tentative`) excluding overlap with busy meetings; free and out-of-office meetings count as zero.
- **Busy status and current time:** Tentative meetings render hatched and free meetings outlined in calendar views (and tagged in Timeline). A live accent line marks the current time across today's column and updates every minute.
- **Adaptive Timeline index:** When Timeline overflows and spans at least two days with events, an index rail runs along its right edge from the newest day with events to the oldest (including empty days between them). As the span grows, the rail adapts from day numbers to Monday labels, event-count bars, and finally month, quarter, or year rows. Click or drag to jump; from the keyboard, <kbd>↑</kbd>/<kbd>↓</kbd> step between days with events, <kbd>Page Up</kbd>/<kbd>Page Down</kbd> jump a week on day rails or a month on month rails, <kbd>Home</kbd>/<kbd>End</kbd> jump to the ends, and <kbd>Enter</kbd> focuses that day's first event.

<table>
  <tr>
    <td width="50%"><img src="../pics/timeline.png" alt="Timeline view"><br><sub>Timeline</sub></td>
    <td width="50%"><img src="../pics/day.png" alt="Day view"><br><sub>Day</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="../pics/workweek.png" alt="Work week view"><br><sub>Work week</sub></td>
    <td width="50%"><img src="../pics/week.png" alt="Week view"><br><sub>Week</sub></td>
  </tr>
</table>

## Filtering, source chips, and entry details

- **Instant filter:** Type in **Filter activity…** on Timeline (<kbd>/</kbd> to focus) to match case-insensitively across commit messages, repositories, branches, GitLab projects, titles, and comments, GitHub titles, actions, comments, and commits, Jira keys and statuses, Figma file names, versions, and comments, and meeting titles, locations, organizers, and descriptions.
- **Find** adds up to five ranked matches to the Timeline as you type. Each event appears once, under its local date. Try a name, ticket key, `owner/repo#42`, or at least seven characters of a commit hash. Click an event to open it. Press <kbd>Enter</kbd> to skip the typing pause or open the best match once results appear. Use <kbd>↓</kbd> and <kbd>↑</kbd> to move through the list. <kbd>Esc</kbd> dismisses ranked matches and returns to the text filter. Export uses the text filter.
- **Dates** narrow Find to one selected day. Try `14 Dec`, `Dec 14, 2026`, `14. Dezember` or `2026-12-14`. Without a year, Find uses the year the selected range ends in, or the previous year if that puts the day in range.
- **Smart suggestions** are off by default. Choose **Settings → General → Smart suggestions → Download and enable** on desktop for a 15.3 MB download from Hugging Face. Then ask “What kept me busy 20 November?” or “Woran habe ich gestern gearbeitet?” to see up to five recent work entries. Find also recognizes today, yesterday, this week and last week in English and German within the selected dates. People searches such as “What did I discuss with Kevin?” match names of visible Git authors and meeting organizers.
- With suggestions enabled, **Related** fills free slots on desktop with offline German and English suggestions. Standalone IDs skip suggestions. If the model is unavailable, direct matches remain visible. Find sends no search request to a server and saves no search history. The filter still appears in the URL.
- **Source chips:** Every connection gets a chip with its label and entry count. Click to toggle a connection; double-click to isolate it, and double-click again to restore all sources.
- Open any entry to see its details. A local Git row can fold in a GitLab push and a GitHub commit with the same SHA. The detail panel shows a section for Git and each attached source.
- **Meeting images.** The desktop app shows alternative text or "Image" in Outlook and Calendar descriptions. Choose **Open image in browser** to contact the image host. Only HTTPS links without embedded credentials qualify. The web dashboard loads eligible images inline as you scroll.

<p align="center">
  <img src="../pics/search.png" width="820" alt="Timeline filtered by the text order history">
</p>

<p align="center">
  <img src="../pics/filter-solo.png" width="820" alt="Work week view showing only Outlook entries">
</p>

<p align="center"><sub>Work week after double-clicking the Outlook chip.</sub></p>

<table>
  <tr>
    <td width="50%"><img src="../pics/detail.png" alt="Detail panel for a Jira entry opened from the Work week view"><br><sub>Entry detail panel</sub></td>
    <td width="50%"><img src="../pics/timeline-detail.png" alt="Detail panel of a merged git/lab entry with Git and GitLab sections"><br><sub>Merged git/lab detail panel</sub></td>
  </tr>
</table>

## Multiple connections, startup checks, and Settings

Add Git, GitLab, GitHub, Jira, Calendar, and Figma as often as you need. You can connect two GitLab servers, multiple Jira instances, local Git alongside WSL distributions, or separate calendars. Outlook and System support one connection each.

- **Typed startup checks:** Each connection runs a non-invasive startup check in the background. When a check or collection fails, Settings names the specific problem (such as access refused, token permission missing, calendar link unavailable, server busy, server unreachable, timed out, not installed, not running, permission needed, or nothing to read), shows token setup links or calendar link guides when applicable, and offers **Check again** whenever re-checking can resolve it.
- **In-app editing with conflict handling:** In the desktop app, every connection has its own Settings pane with live backend validation, write-only secret fields, rename, and remove. If another tool (such as the CLI) edits `config.toml` while you have unsaved changes, Settings detects the conflict, shows what changed on disk, and lets you keep your changes or discard them. In the web dashboard, Settings shows connection status as read-only.
- **Diagnostics:** **Settings → Logs** displays the in-memory log of startup checks, collection runs, cache hits, and config saves, with warning/error filters, copy, and clear.

<table>
  <tr>
    <td width="50%"><img src="../pics/settings-add.png" alt="Add source pane showing added counts and coming soon sources"><br><sub>Add source (desktop app)</sub></td>
    <td width="50%"><img src="../pics/settings-gitlab.png" alt="GitLab source pane with startup check and connection settings in the desktop app"><br><sub>Source settings and startup check</sub></td>
  </tr>
</table>

<p align="center">
  <img src="../pics/settings-logs.png" width="820" alt="Logs pane in Settings">
</p>

## Themes and phone layout

**Settings → General** includes eight themes: Light, Green, Lilac, Solarized, Dim, Mocha, Dark, and Midnight. Until you pick one, Activity Log follows your system light or dark preference automatically.

At widths of 640 px or less, navigation and Settings move to a bottom tab bar, source chips scroll horizontally, and event details and Settings sections open as full-screen sliding pages (disabled under reduced motion). Touch support respects screen safe areas, prevents tap flash and accidental zoom on form fields, and applies hover styles only to hovering pointers. On a touch screen, at any width, pulling Timeline down from the top collects the date range on screen again, as **Collect** does; a mouse, trackpad, or wheel never triggers it, and it is off while a collection runs or while details or Settings cover Timeline.

<p align="center">
  <img src="../pics/theme-picker.png" width="820" alt="Theme picker in Settings, General">
</p>

<table>
  <tr>
    <td width="25%"><img src="../pics/workweek.png" alt="Light theme"><br><sub>Light</sub></td>
    <td width="25%"><img src="../pics/theme-green.png" alt="Green theme"><br><sub>Green</sub></td>
    <td width="25%"><img src="../pics/theme-lilac.png" alt="Lilac theme"><br><sub>Lilac</sub></td>
    <td width="25%"><img src="../pics/theme-solarized.png" alt="Solarized theme"><br><sub>Solarized</sub></td>
  </tr>
  <tr>
    <td width="25%"><img src="../pics/theme-dim.png" alt="Dim theme"><br><sub>Dim</sub></td>
    <td width="25%"><img src="../pics/theme-mocha.png" alt="Mocha theme"><br><sub>Mocha</sub></td>
    <td width="25%"><img src="../pics/theme-dark.png" alt="Dark theme"><br><sub>Dark</sub></td>
    <td width="25%"><img src="../pics/theme-midnight.png" alt="Midnight theme"><br><sub>Midnight</sub></td>
  </tr>
</table>

<table align="center">
  <tr>
    <td align="center"><img src="../pics/phone-mocha.png" width="200" alt="Timeline at phone width in the Mocha theme"><br><sub>Timeline (Mocha)</sub></td>
    <td align="center"><img src="../pics/phone-day.png" width="200" alt="Day view at phone width in the Light theme"><br><sub>Day (Light)</sub></td>
    <td align="center"><img src="../pics/phone-detail.png" width="200" alt="Meeting detail page at phone width"><br><sub>Event details</sub></td>
    <td align="center"><img src="../pics/phone-settings.png" width="200" alt="Settings tab at phone width"><br><sub>Settings tab</sub></td>
  </tr>
</table>

## Links and history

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

The [desktop deep links](../desktop/README.md#deep-links) use the same routes. A copied URL
can include filter text or event identifiers. Review it before sharing.

## Keyboard shortcuts

Press <kbd>?</kbd> outside an input or dialog, or choose **Keyboard shortcuts** at the bottom of the sidebar (on a phone, **Settings → General → Keyboard shortcuts**), for the reference of your platform: every command once, with all its keys, by where it works. The single keys work in the browser and in the desktop app alike; the desktop app adds the <kbd>⌘</kbd>/<kbd>Ctrl</kbd> chords, which a browser keeps for itself. Hold <kbd>Shift</kbd> on its own to see each control's key on it, then let go and press the key.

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
  <img src="../pics/shortcuts-help.png" width="820" alt="Keyboard shortcuts help in the desktop app on macOS: each command with its ⌘ chord or single key, by where it works">
</p>

## Export

The header buttons export the current filtered view (including overnight meetings drawn on calendar views) as **Markdown** grouped by day in your local time zone or as a full **JSON** `ActivityLog` (`meta`, `summary`, `entries`). In the browser, files download as `activity-<first>-<last>.md` or `.json`; in the desktop app, export opens a native save dialog. Ranges span `[start, end)` up to 10 years.

For example, a demo work week with six events exports as follows.

```markdown
# Activity Summary — 2026-11-02 00:00 to 2026-11-07 00:00

Total: 6 events

## Friday, 6 November 2026

- **[gitlab]** merged: Order history page (16:05)
- **[calendar]** Weekly sync (16:00, 30m)
- **[git]** `web-portal` docs: add order history to changelog (15:40)
- **[outlook]** Sprint 47 retro @ Room Ada (14:30, 1h)
- **[outlook]** Sprint 47 review @ Room Ada / Teams (14:00, 1h)
- **[jira]** ACME-151: Flaky e2e: cart badge count after login [Done] (13:15)
```

## Development and accessibility

[Backend operations](src/app/services/backend/backend-contract.ts) use the [generated Rust contract](src/app/generated/).
The browser follows server-sent events. The desktop uses Tauri commands and events. Both validate
incoming runtime messages before updating the view. See the [API event stream](../api/README.md#live-event-stream)
and [dashboard rules](AGENTS.md).

Run `pnpm dashboard:lint`, `pnpm dashboard:typecheck` or `pnpm dashboard:test` from the repository
root to narrow a failure. For `pnpm dashboard:test:layout` and `pnpm verify:dashboard`, first
[set up Chromium](../CONTRIBUTING.md#chromium-for-layout-tests). Check keyboard focus when opening
and closing layers, screen reader announcements, contrast across themes, reduced motion and touch
targets at phone width. [Verification](../CONTRIBUTING.md#verification) includes the production build.
