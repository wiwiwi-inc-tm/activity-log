# Activity Log CLI

Collect and export from a terminal without starting the dashboard or API. See the
[command reference](reference.md) for all subcommands, flags, presets and exit conditions.

## Install

From the repository root with the [Rust toolchain](../CONTRIBUTING.md#requirements) installed, run

```bash
cargo install --path cli --bin activity-log --locked
```

The binary normally goes in `~/.cargo/bin`. It shares the installed app's [settings](../core/README.md#configuration).
For development use `pnpm cli:collect` in place of `activity-log` to work with the
[dev profile](../CONTRIBUTING.md#dev-profile).

## Add a source

If you used 0.0.7, check the [import rules](../core/README.md#upgrading-from-007) first.
For a fresh configuration, choose a local repository with a commit that matches your Git email.
At the `dirs` prompt, enter its full path. Enter alone accepts the [home folder scan](../core/README.md#git).
The second command lists connection IDs, startup status and any web recovery links.

```sh
activity-log sources add git --label Demo
activity-log sources
```

On Windows you can also add a Git connection for a WSL distribution. Use the actual distribution
name and enter paths as seen inside it.

```sh
activity-log sources add git --wsl NixOS
```

For a remote source, choose the matching command. Read the [required permissions](../core/README.md#sources-in-detail)
before entering credentials. For GitHub, Enter accepts the default public site.

```sh
activity-log sources add github
activity-log sources add figma
```

## Collecting activity

Choose dates that cover your commit. The first example includes all of 2–6 November in the
terminal's time zone. The end instant is the start of 7 November. A day can be shorter or longer
than 24 hours. Without a preset, the defaults are 30 days ago through today. A preset takes
precedence over both dates. Weeks start on Monday.

```sh
activity-log --since 2026-11-02 --until 2026-11-06
activity-log --since 2026-11-02 --until 2026-11-06 --format markdown --output reports/demo.md
activity-log --range week --output -
```

The default destination is `logs/activity_log.json` or `logs/activity_log.md` for Markdown.
The CLI creates parent directories and overwrites an existing output file. Use a private destination.
With `--output -` only the export goes to standard output. Status goes to standard error.
In development use `pnpm -s cli:collect` to keep pnpm's banner out of the export too.

Read each connection's result. A skipped source, such as a stopped Outlook, can leave a
successful report empty. With no configured sources the CLI succeeds without writing a report.
A failed source still lets the CLI write the other results before exiting with status 1.
Check the exit status before treating an export as complete. For a failure, inspect the source
list, fix the [connection or permissions](../core/README.md#sources-in-detail) and collect again.

## Managing sources

Use `kind/name` or a name that's unique across kinds. The examples below assume `git/demo` and
`gitlab/oss`. Substitute your own IDs and paths. Each edit uses the desktop app's validation.
For Git, setting `dirs` replaces the whole list. Unsetting it restores the home folder default.

```sh
activity-log sources set git/demo dirs /srv/demo /srv/tools
activity-log sources unset git/demo dirs
```

For [GitLab](../core/README.md#gitlab), enter the server address, token and user at the prompts.
The token prompt hides input. To replace just the token, leave its value off the command line.

```sh
activity-log sources add gitlab --label OSS
activity-log sources set gitlab/oss token
```

For automation, supply one line of secret input on standard input using `-`. A changed server
origin needs a fresh token. In a terminal the CLI prompts for it. Outside a terminal use
`--secret -` to save both together. Never put a token in the argument list. These are separate
examples, each requiring its own input.

```sh
activity-log sources set gitlab/oss token -
activity-log sources set gitlab/oss url https://gitlab.example.org --secret -
```

Renaming changes the label and keeps the ID. Remove a connection only if you no longer want it.

```sh
activity-log sources rename gitlab/oss Community
activity-log sources remove gitlab/oss
```

## Editing and recovery

Check the active file before editing. `--config` selects an explicit path ahead of
`ACTIVITY_LOG_CONFIG` and the OS default.

```sh
activity-log config path
activity-log config edit
```

The editor (`$VISUAL` or `$EDITOR`) gets a private copy. If another writer changes the original
in the meantime, reopen it and reapply your edits. When the key is unavailable, newly typed secrets
can be saved **in plain text** with a warning. A changed binding can leave an old sealed value
unusable. Restore [store access](../core/README.md#secrets) and enter the secret again.

If the [0.0.7 import](../core/README.md#upgrading-from-007) is waiting, resolve the file or
keychain problem and list sources again. Only if you want to give up that import and configure
the sources yourself, run

```sh
activity-log config skip-import
```

## Development

[Argument parsing](src/main.rs) and [local day boundaries](src/range/mod.rs) feed the
[shared collector and export code](../core/README.md#backend). Run `pnpm cli:test` from the
repository root. This package also builds [`generate-ts`](src/generate_ts.rs) for
[contract generation](../CONTRIBUTING.md#common-tasks) and [`check-update-files`](src/bin/check-update-files/main.rs)
for [release signing](../RELEASING.md#update-signing).
