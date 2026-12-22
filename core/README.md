# Sources and settings

Add a connection in [desktop Settings](../dashboard/README.md#multiple-connections-startup-checks-and-settings)
or with the [CLI](../cli/README.md#add-a-source). Choose a source below for the permissions it needs,
then see [configuration](#configuration), [secrets](#secrets)
or the [per-day cache](#per-day-cache). For the Rust crate, see [Backend](#backend).

## Sources in detail

| Source                | What it collects                                                | Platforms             | Multiple connections | Cached on disk |
| --------------------- | --------------------------------------------------------------- | --------------------- | -------------------- | -------------- |
| [Git](#git)           | Commits (local and WSL on Windows) and local stashes            | Windows, macOS, Linux | Yes                  | No             |
| [GitLab](#gitlab)     | Merge requests, pushes, comments, and reviews                   | Windows, macOS, Linux | Yes                  | Yes            |
| [GitHub](#github)     | Pull requests, reviews, issues, comments, commits, and releases | Windows, macOS, Linux | Yes                  | Yes            |
| [Jira](#jira)         | Issues assigned to or reported by you (Jira Cloud, Data Center) | Windows, macOS, Linux | Yes                  | Yes            |
| [Outlook](#outlook)   | Calendar meetings from the running Outlook desktop app          | Windows, macOS        | No                   | No             |
| [Calendar](#calendar) | Events from `https://`/`webcal://` ICS feeds or `.ics` files    | Windows, macOS, Linux | Yes                  | No             |
| [System](#system)     | Boot, shutdown, and (macOS) sleep/wake sessions                 | Windows, macOS        | No                   | No             |
| [Figma](#figma)       | Versions, edit checkpoints, comments, and replies               | Windows, macOS, Linux | Yes                  | Yes            |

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
- **Permissions & limits.** No token is needed. Grant read access to the configured folders and configure at least one matching `user.email`. Commits whose committer time is more than 30 days before the range are only read at a ref tip.
- **Local folders.** Set `dirs` to a list of repository or search folders. Use full paths. An unset list defaults to your home folder and `[]` scans nothing. A root with `.git` is read directly. Otherwise the scan looks for repositories up to four levels below it and stops descending when it finds one.
- **Skipped folders.** Local searches skip `node_modules`, `AppData`, `.direnv`, `target`, `.cache`, `.cargo`, `.rustup` and `.Trash` anywhere, plus `Library`, `.local/share`, `Pictures`, `Music`, `Movies` and `Videos` under your home folder. A skipped folder that is itself a repository is still read. To search inside one, give it explicitly.
- **WSL on Windows.** Set `wsl` to the distribution name. **Add source** offers this computer and user distributions, skipping Docker, Rancher and Podman distributions. Install Git inside the distribution. Use absolute Linux paths or `~` (the default) and `~/path`. Outside a repository root the distribution searches for `.git` with `find -maxdepth 4`. The local skip list applies only to local disks.
- **macOS access.** For a denied folder, follow the [desktop permission steps](../desktop/README.md#permissions-and-recovery).

</td>
<td width="44%" valign="top"><img src="../pics/source-git.png" alt="Detail panel of a Git commit"></td>
</tr>
</table>

### GitLab

<table>
<tr>
<td width="56%" valign="top">

- **Entries:** One per event in the GitLab event feed of the configured `user`. The title is the event's target title when available; a push that GitLab files under its project has none, so its action is the title.
- **Timeline line:** The project path when available and a readable action such as **Commented on merge request !12**, **Pushed to main**, or **Pushed new branch feature-x**. For events without a target title, the action is shown as the title.
- **Detail panel:** Action, Title, Project, Target type, MR (`!iid`), Issue (`#iid`), Branch, Commits, File, Comment, Resolved. The panel links to a merge request or issue when Activity Log can build its URL on the configured GitLab origin.
- **Project details:** Activity Log looks up the current project path and URL after reading the day cache, starting with the most recent activity. It allows up to 20 project lookups and up to 5 seconds within the shared 20-second annotation deadline. Change stacks have a separate request allowance. A failed or skipped lookup leaves the event available.
- **Merge:** Push events (`pushedTo`, `pushedNew`) whose commit SHA matches a local Git commit fold into that commit's **git/lab** entry.
- **Stack:** When a merge request event's merge request is still open and part of a stack, its detail panel shows a **Stack** section: the branch it builds on, the open merge requests below it, and those built on it, each linked to its page on the configured GitLab server. Stack lookups use live data (never cached, up to 50 requests within the shared 20-second annotation deadline; capped at 12 changes per direction and 30 members), which can delay settling by up to about 22 seconds on a slow server. Without merge request read access, entries still show without stacks and **Settings → Logs** says why.
- **Token & permissions:** Needs a personal access token with `read_api` (or `api`) scope. **Create token** beside the token field opens your GitLab instance, including its context path; choose **Legacy token** if offered and select `read_api` if the form leaves it unset. [GitLab personal access tokens](https://docs.gitlab.com/user/profile/personal_access_tokens/)
- **Configuration:** `token` and `user` (required), and `url` (optional, `https://gitlab.com` when empty; set it for a self-hosted GitLab). The settings show the default in the empty field and nothing is written for it. Tokens are sent only to the configured origin, or to gitlab.com when `url` is empty (cross-origin redirects are rejected). Uses the [per-day cache](#per-day-cache).

</td>
<td width="44%" valign="top"><img src="../pics/source-gitlab.png" alt="Detail panel of a GitLab merged event"></td>
</tr>
</table>

### GitHub

- **Entries:** Pull requests and issues you opened, reviews you submitted (with state), conversation comments on pull requests and issues, inline review comments from found reviews, pull request merges and PR or issue closes attributed to you (from GitHub's involvement and review searches), default-branch commits, and published releases and prereleases attributed to you in repositories with commit contributions in the requested window.
- **Timeline line:** Repository and a readable action such as **Opened pull request #12**, **Merged pull request #12**, **Closed issue #5**, **Reviewed pull request #12 (approved)**, or **Commented on src/main.rs in pull request #12**. Commits show the repository, branch (`Committed to main`), and 7-character SHA. Releases show the repository and tag, such as **Published release v1.2.0**.
- **Detail panel:** Action, Repository, and PR (`#number`), Issue (`#number`), Commit (full SHA), or release Tag, plus File for inline review comments and trimmed plain-text Comment body when present. Links to the item, commit, or release when GitHub returns a URL on the configured web origin.
- **Merge:** Default-branch commits (`committed`) whose full SHA matches a local Git commit fold into that commit's local Git entry (alongside any matching GitLab push).
- **Stack:** Open pull requests (opened, reviewed, commented on, or closed and later reopened) show a **Stack** section when part of a stack; merged pull requests skip stack lookup. Activity Log reads native GitHub stacks first and falls back to walking open pull requests between branches when native membership is unavailable or unsupported. Stack lookups use live data (never cached, up to 50 requests and 20 seconds; capped at 12 changes per direction and 30 members), which can delay settling by up to about 22 seconds on a slow server.
- **Token & permissions:** **Create fine-grained token** beside the token field opens your GitHub site with 365 days and read-only **Metadata**, **Pull requests**, **Issues**, and **Contents** prefilled. Choose one owner and the repositories to include, and follow any approval, SSO, or shorter lifetime your organization requires. Commit history and releases require **Contents**. [Create a fine-grained token on GitHub.com](https://github.com/settings/personal-access-tokens/new?name=Activity+Log&description=Read+activity+for+Activity+Log&metadata=read&pull_requests=read&issues=read&contents=read&expires_in=365) If you need a **classic token**, grant `repo` (Activity Log makes read-only requests) and authorize it for SSO if required. [Authorize a classic token for SSO](https://docs.github.com/en/authentication/authenticating-with-single-sign-on/authorizing-a-personal-access-token-for-use-with-single-sign-on)
- **Configuration:** `token` (required, one connection per account) and `url` (optional, `https://github.com` when empty). Add **GitHub** in the desktop app or use the [CLI](../cli/README.md#add-a-source), where Enter keeps the default URL. For another site, use `https://<tenant>.ghe.com` or your GitHub Enterprise Server web URL (without `/api/v3` or `/api/graphql`). Activity Log derives and pins the API endpoints and seals the token for the web origin ([ADR 0007](../docs/adr/0007-github-api-origin.md)). Uses the [per-day cache](#per-day-cache).
- **Limits:** Commits cover default-branch history only and use the commit date; a repository may be omitted when GitHub assigns its contribution to an author date outside the requested range. Inline review comments use their review's submission time, while conversation comments use their creation time. Merge and close searches miss actions outside GitHub's involvement and review qualifiers, allow up to 24 search requests and 24 close-timeline continuations per 364-day window (warning when limits are reached), and refreshing a settled day after its TTL can drop an earlier close if the item was later re-closed. Settled GitHub days stay fresh for 30 days, so repositories you grant access to later appear as cached days are re-fetched.
- **Release coverage:** GitHub attributes releases by author. A release-only repository can be missed when you have no commit contribution there in the window. A draft created before the window can be missed if it is published in the window but falls beyond the scanned pages. Each repository gets up to three pages of 100 releases. There are up to 24 continuation requests per window. The scan warns when a cap cuts it short.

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
- **Token & permissions (Cloud):** Needs your Atlassian account email and a classic API token (Basic authentication), sent only to the site's own address over `https` with certificate checks on. **Create token** opens [Atlassian's API tokens page](https://id.atlassian.com/manage-profile/security/api-tokens). Choose **Create API token**, not the one with scopes: scoped tokens and service accounts work only through Atlassian's `api.atlassian.com` gateway, which is not supported yet.
- **Token & permissions (Data Center):** Needs a Personal Access Token (Bearer authentication); the token uses your Jira account permissions. **Create token** opens your Jira profile, including the installed context path. Choose **Personal access tokens → Create token**. [Jira Data Center personal access tokens](https://confluence.atlassian.com/enterprise/using-personal-access-tokens-1026032365.html)
- **Configuration:** `url` (required; every site has its own address, so it has no default), `email` (your Atlassian account email on Cloud; leave it empty for Data Center), `token` (required: an API token on Cloud, a personal access token on Data Center), and `insecure` (optional, a switch in the settings, off by default, to accept self-signed certificates; Data Center only). Uses the [per-day cache](#per-day-cache).
- **Limits:** Jira must identify the token's account on startup: Data Center by its account `key` (an anonymous reply reports a credential refusal), Cloud by its `accountId`. Each Cloud search page must name the same account (`X-AAccountId`); a page that names none fails the collection, and one that names another account counts as a change of account. Search responses must include an `issues` list ([Jira Data Center REST response headers](https://developer.atlassian.com/server/jira/platform/about-the-jira-server-rest-apis/#special-request-and-response-headers)). A Cloud search reads at most 200 pages of 50 issues. Status changes outside Jira's embedded changelog page are omitted with a warning, and `issueUpdated` reflects only an issue's latest non-status update.

</td>
<td width="44%" valign="top"><img src="../pics/source-jira.png" alt="Detail panel of a Jira status change"></td>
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
- **Recovery.** See [desktop permissions and recovery](../desktop/README.md#permissions-and-recovery) for Automation access, launching Outlook and rechecking the connection.

</td>
<td width="44%" valign="top"><img src="../pics/source-outlook.png" alt="Detail panel of an Outlook meeting"></td>
</tr>
</table>

### Calendar

<table>
<tr>
<td width="56%" valign="top">

- **Entries:** Non-cancelled, non-all-day events from an ICS feed overlapping the date range, with recurring series expanded (including moved and cancelled occurrences). Meetings without a title display as `(No title)`.
- **Timeline line:** duration · location · `org:` organizer
- **Detail panel:** Title, Duration, Status (busy status), Location, Organizer, **Join meeting** button (Teams, Zoom, Google Meet, Webex, or calendar conference properties, `https://` only), and formatted Description (capped at 4,000 characters; unwraps Outlook Safe Links, trims Teams dial-in blocks, drops tracking pixels and `cid:` attachments, and opens links in your browser).
- **Permissions & limits:** A published `https://` or `webcal://` ICS link grants read access, so plain `http://` and HTTPS-to-HTTP redirects are refused and the link is sealed as a secret. Local `.ics` files need read access on disk. Recurring expansion is capped at 50,000 occurrences per series and 200,000 per feed (with a warning). Floating times and unknown time zones use the machine's local time zone (unknown `TZID`s log a warning). Feeds are not cached on disk.
- **Configuration:** `ics_url` (required): an `https://` or `webcal://` URL (fetched over HTTPS), or an absolute path / `file://` URL to a local `.ics` file. Diagnostics report only the host and safe HTTP status, never the link. **Where do I find my calendar link?** beside the field gives steps for Microsoft 365, Outlook.com, Google Calendar, iCloud, and Fastmail. If a remote feed returns a non-busy HTTP 401, 403, or 404, Settings shows recovery steps to replace it. Share calendar links only with apps you trust; anyone with a published link can read the details you published.

</td>
<td width="44%" valign="top"><img src="../pics/source-calendar.png" alt="Detail panel of a Calendar meeting"></td>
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
<td width="44%" valign="top"><img src="../pics/source-system.png" alt="Detail panel of a System boot event"></td>
</tr>
</table>

### Figma

- **Entries:** Named versions, unlabeled edit checkpoints, comments, and replies credited to your Figma account.
- **Timeline line:** `Saved version “…”`, `Edited`, `Commented`, or `Replied`.
- **Detail panel:** File and Kind, plus Version and Description for named versions, Comment for comments and replies, and Resolved for top-level comments. **Open in Figma** opens the file or the comment's node (for replies, the root comment's node) when available.
- **Token & permissions:** Choose **Settings → Add source → Figma** or use the [CLI](../cli/README.md#add-a-source). **Create token** opens Figma settings. Under **Security**, generate a personal access token with `current_user:read`, `file_versions:read`, `file_comments:read`, and `file_metadata:read`. Add `folders:read` to use `teams`. Figma limits token expiry to 90 days; replace the saved token when it expires. [Create a Figma personal access token](https://developers.figma.com/docs/rest-api/personal-access-tokens/) · [Figma folder endpoints](https://developers.figma.com/docs/rest-api/folders-endpoints/) · [Figma token expiry](https://developers.figma.com/docs/rest-api/changelog/#april-28-2025)
- **Configuration:** `token` (required), optional `files` list (Figma file or branch links or keys), and optional `teams` list (team links or numeric team IDs from your own Figma organization). On macOS and Windows, Activity Log also discovers files in open Figma desktop tabs for the same account. Add a file link or team, or open a file in the Figma desktop app to start collecting. Uses the [per-day cache](#per-day-cache).
- **Discovery and limits.** Figma can't list your teams through its API. Add drafts through `files` or desktop tabs because drafts have no team.

  A private file book beside the day cache remembers tab- and team-discovered files after tabs close and prunes entries after 60 days without a sighting or contribution. If any day to fetch is today or yesterday in UTC, each connection reuses a complete team folder tree for 24 hours and lists each folder’s files once per run. Other fetches use remembered sightings and discover only teams without a saved tree. A fully cached range needs no discovery.

  Team sightings select a file when its saved modification is at or after the fetched range's start, so a past-only run can miss newly changed files until a recent run lists its folder again, and a comment on an otherwise untouched team file may be missed (add it to `files` to read it on every fetched range). Removing a team stops its sightings immediately; a tab-discovered file stays eligible under the tab rule even if also listed in a team.

  A newly discovered file can take up to 7 days to appear on older cached days. If the token cannot read an item in `files` or `teams`, collection fails and names that item's position; lost discovered files are skipped with a warning and retried at most daily or when their tab reappears.

- **Request costs:** Each file read uses one metadata request and one comments request per fetched range, plus one version-history request per page unless fresh metadata shows the file's last modification predates the range. Discovering a team uses one request for its top-level folders and one for each folder's subfolders; refreshing its file list uses one request per folder. Folder and file listings, comments, and version history count toward Figma's Tier 2 limits (up to five requests per minute on a View or Collab seat). [Figma rate limits](https://developers.figma.com/docs/rest-api/rate-limits/)

## Configuration

### Config file

The desktop app, API server, and CLI share one TOML file: `activity-log/config.toml` inside the OS config directory (`%APPDATA%` on Windows, `~/Library/Application Support` on macOS, `$XDG_CONFIG_HOME` or `~/.config` on Linux). Override it with `ACTIVITY_LOG_CONFIG` or `--config <path>` (CLI and API server). See [CLI configuration commands](../cli/README.md#editing-and-recovery) to locate or edit the file.

Each connection has its own TOML table. Here are examples of the lowercase keys for each kind.
The addresses, paths and secret values are illustrative. The shortened sealed value cannot be
opened. Use the app or CLI to save real secrets. Never share a settings file.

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
dirs = ["/srv/demo"]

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
- **Connection names and labels:** A connection's ID is `<kind>/<name>` (for example `gitlab/oss`). If you omit `name`, Activity Log derives it from `label` (`Work GitLab` → `work-gitlab`). A saved `name` stays fixed when you edit the label. In a hand-written table without a `name`, changing the label can change the ID. Duplicate names are numbered (`work-2`) with a warning.
- **Private writes and locking:** Because `config.toml` holds tokens, Activity Log writes it atomically through a verified owner-only staging folder under a `config.toml.lock` lock (macOS, Linux, and Windows). Unprotectable locations (FAT, exFAT, network shares, or folders writable by other accounts) are refused before writing.
- **Live reload.** The desktop app and API server check `config.toml` every 2 seconds and install edits once stable for 0.2 seconds. The API also checks before answering activity, provider, runtime state, collect and recheck requests. If parsing fails, the app logs only the line and column and keeps the last valid configuration.

If a writer holds the lock, wait and retry. After a conflict, review the new file before reapplying
your changes. If a location can't protect the file, choose a local folder only you can write to.
Without an OS settings folder or an explicit path, there are no sources and saves fail. A shared
file can still be read. The first successful read checks access and can warn you to restrict it.

### Secrets

The desktop and CLI seal new tokens and calendar addresses on structured saves. The value in
`config.toml` looks like `token = { sealed = "v1:…" }`. Plaintext also works, so keep the entire
file private. The OS store is macOS Keychain, Windows Credential Manager or a Linux Secret Service
such as GNOME Keyring or KWallet.

- **Where the key lives.** The installed desktop app seals only with the OS store. It can read a CLI key file. The CLI uses the OS store first. If it's unavailable (for example on a headless Linux machine), the CLI warns once and falls back to `activity-log/secret.key` in the local data directory. A refusal doesn't trigger that fallback. Unlock the store or retry from a desktop session where it can ask for access. On Linux, start a keyring service if none is running. The API never saves tokens. Settings shows when the key is outside the OS store.
- **Binding.** GitLab, GitHub and Jira tokens are sealed for the configured origin (scheme, host and port). Changing it requires the token again. An empty GitHub or GitLab URL means the public server, even for a hand-written token. A Jira token also binds to `insecure`. Changing the Jira Cloud email keeps the token but can change the account. Figma uses a fixed API origin. Use the [CLI's combined edit](../cli/README.md#managing-sources) to change a binding without an interactive prompt. A structured save needs a valid binding.
- **Typed by hand:** a token written into the file as plain text still works; it is sealed the next time a token is saved, or at the desktop app's start where the keychain needs no dialog. `config edit` seals a token typed there when it can, and otherwise saves it as typed, with a warning.
- **Don't sync `config.toml` between computers:** each computer has its own key, so a token entered on one cannot be opened on the other, and the settings ask for it again there. The same happens after the keychain is reset or the key file deleted. Enter the affected secrets again.
- **On macOS** the keychain asks once whether Activity Log may use its key, after each update of the app (and for the CLI after each new build).

### Environment variables

These optional variables control file locations, API port, and cache TTL. Set them in the shell or service that starts Activity Log. Activity Log does not load environment variables from `.env`.

| Variable                       | Description                                                                                                                   | Default                                               |
| ------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| `ACTIVITY_LOG_CONFIG`          | Path to `config.toml`                                                                                                         | OS config directory                                   |
| `ACTIVITY_LOG_SECRET_STORE`    | Where the key to the secrets lives: `os` (the keychain only) or `file` (the key file, for SSH or CI); CLI and API server only | the keychain, else the key file                       |
| `ACTIVITY_LOG_SECRET_KEY_FILE` | Path of the key file (a Docker volume, tests)                                                                                 | `activity-log/secret.key` in the local data directory |
| `ACTIVITY_LOG_PROFILE`         | `dev` for the [dev profile](../CONTRIBUTING.md#dev-profile) (debug builds only; the development scripts set it)               | unset                                                 |
| `PORT`                         | Rocket API port (`pnpm dev` and `pnpm api:dev` set `3001`)                                                                    | `3000`                                                |
| `CACHE_TTL_MINUTES`            | Minutes that recent cached API days stay fresh                                                                                | `5`                                                   |
| `ACTIVITY_LOG_CACHE_DIR`       | Directory for per-day cache files                                                                                             | OS cache directory                                    |

The local data directory is `%LOCALAPPDATA%` on Windows, `~/Library/Application Support` on
macOS and `$XDG_DATA_HOME` or `~/.local/share` on Linux. For a CLI session without interactive
keychain access, such as SSH, `ACTIVITY_LOG_SECRET_STORE=file` selects the key file. Use `os` to
forbid fallback. The installed desktop ignores this selection.

### Per-day cache

GitLab, GitHub, Jira, and Figma results are cached on disk by UTC calendar day under `activity-log/cache` in the OS cache directory (`%LOCALAPPDATA%` on Windows, `~/Library/Caches` on macOS, `$XDG_CACHE_HOME` or `~/.cache` on Linux), or `ACTIVITY_LOG_CACHE_DIR`.

The dashboard and CLI warn when a source returns usable results with known gaps, even on a cache hit. The CLI writes the warning to standard error and keeps it out of exports. For a temporary partial response, collect again after 15 minutes or once any longer server wait ends. Shorter cache lifetimes still apply. Access restrictions, source limits and unreadable records keep the usual expiry.

Choose **Refresh** to fetch the visible date range again, including fresh cached days. This can restore activity after access changes. Server waits, source limits and Figma’s retry delays for missing files still apply. **Collect** and its shortcuts keep using fresh cached days.

Older cached days have no information about gaps until they refresh. Older app versions may discard that information when rewriting the cache.

- **Minimal fetches:** By default, a collection serves fresh cached days and fetches only missing or stale days, newest first. Fresh days between two stale spans are not re-fetched. GitLab, GitHub, and Figma fetch up to **92 contiguous UTC days** at once and save each chunk as it finishes. Jira fetches each whole stale span because its API query has only a lower time bound.
- **Recent vs settled days:** A UTC day is **settled** once it was fetched at least **1 hour after that UTC day ended**; settled days stay fresh for **30 days** for GitHub and **7 days** for GitLab, Jira, and Figma. Any day fetched while still running or within 1 hour after it ended is **recent** and stays fresh for `CACHE_TTL_MINUTES` (default **5 minutes**). Days not refreshed for **60 days** are pruned.
- **Account-scoped and private:** Each cache file is keyed by connection settings and the authenticated principal from the startup check (Jira `/myself`, GitLab and GitHub `/user`, and Figma `/v1/me`), so switching tokens to another account never serves the previous account's cache. Connections without a verified identity or with a query or fragment in the URL skip the cache. Activity Log rejects URLs with a username or password. Cache files are owner-only; if the cache directory cannot enforce privacy, Activity Log collects uncached and logs a warning once.
- **Safe across processes:** The desktop app, API server, and CLI can share one cache directory. Each process fetches without holding a lock, then locks the file, merges only the days it fetched (keeping the stored day on ties or newer stored timestamps), and writes atomically.

### When a server asks Activity Log to wait

A busy server can send a `Retry-After` delay or date. Activity Log pauses requests for that connection and account, including **Check again**. An eligible API request can retry once after a wait of up to 10 seconds. A busy response without a usable delay starts no new wait.

If an account check still ends busy after a positive wait, the app may show fresh cached days or keep entries already on screen for the same account and settings. It skips new downloads and project or stack lookups for that run. After the wait ends, request a collection or choose **Check again** to verify the account. Activity Log schedules no background retry. If verification finds another account or the server refuses the credentials, the app drops the previous account's entries.

Waits are separate for each connection and process.

A replacement token can be checked, but verifying the same account preserves its wait. **Check again** cannot shorten even a very long wait. A delay too large to represent has no automatic expiry.

For a verified account, the wait is forgotten when the app or API server restarts, the connection is removed, or the effective server address or Calendar link changes. Editing a label keeps the wait if the connection ID stays the same. See [connection names and labels](#config-file) for hand-written tables without a `name`.

Each CLI invocation starts fresh. Local calendar files are unaffected.

## Backend

The [collector](src/lib.rs) uses [provider adapters](src/provider/) for checks, identity and
[collection](src/collect/). The [runtime](src/runtime/) shares live state between callers within
each API or desktop process. When a different account is confirmed, its connection loses the
previous account's entries. A transient failure can leave entries from the same account visible
with degraded status. GitLab project and change stack lookups run after the cache
unless a [server wait](#when-a-server-asks-activity-log-to-wait) prevents them.

The [aggregator](src/aggregator/) orders entries newest first. A local Git row can take one
matching push from GitLab and one commit from GitHub by full SHA and still counts as one fold.
Unpaired events remain separate. The [exporter](src/export/) renders JSON or Markdown using the
reader's time zone for day boundaries. The [Rust models](src/model/) own the contract. The
[TypeScript generator](src/ts/mod.rs) supplies the dashboard. For desktop Find, it exports
`RelatedRequest` (query and visible titles), `RelatedResponse` (title positions or an intent)
and the commands to check, change and use [optional smart suggestions](../desktop/README.md#offline-find).
Direct Find runs in the dashboard without a model.

Read the [core rules](AGENTS.md) and decisions on [connections](../docs/adr/0005-provider-connections.md),
[sealed secrets](../docs/adr/0006-secure-secrets.md), [GitHub origins](../docs/adr/0007-github-api-origin.md)
and [Figma discovery](../docs/adr/0008-figma-file-discovery.md). Run `pnpm core:test` from the
repository root. Host tests cover Windows XML parsing, query construction and provider metadata.
See [native verification](../CONTRIBUTING.md#verification) for the OS integrations.
