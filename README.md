<p align="center">
  <img src="dashboard/src/favicon.svg" width="96" alt="Activity Log logo">
</p>

<h1 align="center">Activity Log</h1>

Activity Log shows your commits, reviews, issues, meetings, design edits and system sessions
in one local timeline. Filter a week down to one project, see how much
time you spent in meetings or export the result as Markdown or JSON.

<p align="center">
  <img src="pics/workweek.png" alt="Work week view in the Light theme">
</p>

<p align="center"><sub>Work week view. All screenshots use demo data.</sub></p>

## Getting started

1. Install the [desktop app](desktop/README.md) from [GitHub Releases](https://github.com/wiwiwi-inc-tm/activity-log/releases) when available, or [build it from source](desktop/README.md#build-from-source).
2. On a fresh install, try **Add source → Git**. No token is needed. Adding Git can start a scan
   of your home folder immediately, up to four levels deep with [some folders skipped](core/README.md#git).
   Replace the default in **Git Dirs** with the full path of one small, readable repository and choose **Save settings**.
   To limit even the first scan, [add Git with the CLI](cli/README.md#add-a-source) before opening the app.
3. Choose a range that includes a commit you authored with your configured Git email. Open **Timeline**
   and select the commit to see its details. If it's missing, check the folder, author email and date,
   then open the source in **Settings**, choose **Check again** and look in **Settings → Logs**.

The desktop app and local web dashboard show results as connections finish. Collection and exports
run on your machine. Remote sources contact the services you configure, and supported desktop
bundles [check GitHub Releases for updates](desktop/README.md#updating-the-app). Keep settings,
cache files and exports private.

## Find activity

Type a name, date, ticket key or commit hash in the Timeline filter. **Find** adds up to five matches
to the same day cards as the text filter. Click a row to see its details or press Enter to open
the best match once it appears. Export follows the text filter.

Direct Find works offline in the browser and desktop app without a model. For optional
German and English suggestions, open **Settings → General → Smart suggestions** on desktop
and choose **Download and enable** (15.3 MB). Searches stay on your computer. Turn suggestions
off to remove the model.

## Platform support

Git, GitLab, GitHub, Jira (Cloud and Data Center), Calendar (ICS) and Figma work on Windows,
macOS and Linux. Outlook and System require Windows or macOS. Git can also read WSL distributions
on Windows. Figma can discover open desktop tabs on Windows and macOS.

## Guides

| I want to                                                             | Start here                                                                                               |
| --------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| Install or update the app, grant permissions or open a deep link      | [Desktop](desktop/README.md)                                                                             |
| Use the browser, switch views, filter, navigate by keyboard or export | [Dashboard](dashboard/README.md)                                                                         |
| Collect from a terminal or manage connections                         | [CLI](cli/README.md) · [Command reference](cli/reference.md)                                             |
| Set up a provider, restore access or understand the cache             | [Sources](core/README.md#sources-in-detail) · [Configuration](core/README.md#configuration)              |
| Read or subscribe to local activity over HTTP                         | [Rocket API](api/README.md)                                                                              |
| Develop with separate settings or run checks                          | [Contributing](CONTRIBUTING.md) · [Verification](CONTRIBUTING.md#verification)                           |
| Understand the backend or ship a release                              | [Core](core/README.md#backend) · [Architecture decisions](docs/adr/) · [Releases](RELEASING.md#releases) |

## Contributing

[Report a bug or propose a change](CONTRIBUTING.md). [Report security problems privately](SECURITY.md).

## License

Activity Log is released under the [MIT License](LICENSE).
See [third-party notices](dashboard/src/assets/third-party/related.txt) for the desktop search
model and runtime. You can also read them in **Settings → General** on desktop.
