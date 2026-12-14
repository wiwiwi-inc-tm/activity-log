# Security policy

## Reporting a vulnerability

Please report security problems privately through GitHub's
[private vulnerability reporting](https://github.com/wiwiwi-inc-tm/activity-log/security/advisories/new)
(the repository's **Security** tab › **Report a vulnerability**). Do not open a public issue, pull
request or discussion for it.

Say what an attacker needs to start with, what they get, and how to reproduce it on the latest
`main`. Leave real tokens, hostnames and activity out of the report; demo values are enough. You
will get an answer in the advisory thread; a fix is prepared there and released before the details
are made public.

Report a leaked update signing key, or its password, the same way. There is one key: a new key
means a new release that everyone installs by hand once
([Release guide › Update signing](RELEASING.md#update-signing)).

Security fixes go to the latest release and to `main`. Older releases are not patched; update to
the latest one.

## What Activity Log protects

Activity Log runs on your own machine and reads your own activity. What matters is that nothing
reaches anyone you did not configure:

- **Secrets.** GitLab, GitHub, Jira and Figma tokens and calendar feed addresses in `config.toml`
  are sealed with a key kept in the OS secure store (Keychain, Credential Manager, Secret Service),
  or a key file where there is none, and bound to the server they were entered for ([ADR 0006](docs/adr/0006-secure-secrets.md)). A
  token readable as plain text in the file, in a log line, in an error message, in the cache or in an
  export, or sent to another origin than the one it was configured for, is a vulnerability.
- **Local files.** The settings, the cache and the key file are written owner-only. A path where
  another account on the same machine can read or replace them is a vulnerability.
- **The dashboard.** Text from a source (commit messages, issue titles, meeting descriptions) is
  untrusted. Script running from it in the dashboard or the desktop app, or Markdown in an export
  that changes the document's structure, is a vulnerability.
- **Links.** `activity-log:` deep links and links in entries only navigate. One that does more is a
  vulnerability.
- **Updates.** The desktop app installs only an installer signed with the one key it embeds
  (minisign, with the version in the signed comment), and only for a stable version newer than its
  own. Tauri's updater checks the signature and the signed version when it downloads the file and
  again when it installs it; nothing unsigned is handed to the installer. You consent in the app:
  the release notes come before the download, and a confirmation before the install. The web view
  has no updater or process permission, but it can ask the desktop app to download and install the
  update on offer, so a script in it could start that install; it can't pick another file or
  version. Every request and redirect, the download included, must use HTTPS. The release notes in
  `latest.json` are not signed; the app shows them as plain text, never as markup, a link or an
  image. The private key is password-protected, and Release reads it only in its signing job on
  `main`, from the `release` environment. An installed update without a valid signature, or for a
  version that isn't a newer stable one, is a vulnerability.

## Intended behaviour

- The API server (`cargo run -p api`) has no authentication. It listens on `localhost` only and is
  meant for the browser dashboard on the same machine; exposing it on a network is a configuration
  choice, not a vulnerability.
- Whoever runs as your OS user can read what you can: your config, your cache and the key in your
  secure store. An attacker who already runs code as you is out of scope.
- The servers you configure (GitLab, GitHub, Jira, Figma, a calendar feed) are trusted with the token you gave
  them. What their answers can make Activity Log do beyond showing data stays in scope.
- `latest.json` is not signed, and its entries name the download address. Whoever can publish
  releases in this repository, or break its TLS, can withhold an update, offer one that fails its
  checks, or have the app download a large file from any HTTPS host, which the updater reads whole
  into memory before checking it. Without the signing key they can't install anything.
- A DEB or RPM install updates as root. Tauri's updater checks the package's signature in memory,
  then writes the package to a new folder in the first of `TMPDIR` (or `/tmp`), your cache
  folder and the app's folder that takes it, and has `pkexec` or `sudo` install it from there.
  Between the check and the install, another process running as your user could replace the file
  and so gain root once you enter your password; that attacker already runs code as you (out of
  scope above), though this window lets them reach root. The updater sets no mode on that folder, so
  it gets `0777` minus your umask: under a loose umask, an inherited default ACL, or a parent folder
  others can write to without the sticky bit, another local account could replace the package too.
  Both come from how Tauri's updater stages packages, and both are accepted. If that matters to you,
  use the AppImage, or install DEB and RPM updates yourself from the release page.
