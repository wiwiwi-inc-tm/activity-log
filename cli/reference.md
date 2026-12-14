# CLI reference

Generated from Clap. Run `pnpm cli:reference:generate` to update it.

## `activity-log`

```text
Collects your activity, or manages the sources it is collected from

Usage: activity-log [OPTIONS] [COMMAND]

Commands:
  sources  List the sources with their status, or add, change and remove them
  config   Show or edit the config file
  help     Print this message or the help of the given subcommand(s)

Options:
      --config <PATH>
          The config file; default: ACTIVITY_LOG_CONFIG, else activity-log/config.toml in the OS config folder

      --since <YYYY-MM-DD>
          First local day

      --until <YYYY-MM-DD>
          Last local day

      --output <PATH>
          Where the export goes, `-` for standard output; default: logs/activity_log.json or .md

      --range <RANGE>
          A range of days instead of --since and --until; weeks start on Monday

          [possible values: today, yesterday, week, lastweek, month, lastmonth]

      --format <FORMAT>
          [default: json]
          [possible values: json, markdown]

  -h, --help
          Print help

  -V, --version
          Print version

Exit status: 0 when every source was collected or skipped (not supported on this OS, not installed, not running, nothing to read); 1 when a source failed (timed out, not configured, credentials refused, token scope missing, calendar link unavailable, server busy, server unreachable, permission denied, check failed, collection failed, no key from the secure store), after the export of the others is written, or on any error, an invalid flag or value included.
```

## `activity-log sources`

```text
List the sources with their status, or add, change and remove them

Usage: activity-log sources [OPTIONS] [COMMAND]

Commands:
  add     Add a source, such as a GitLab account; asks for its values
  set     Set a value, such as `sources set gitlab/work url https://…`; asks when no value is given, without echo for tokens
  unset   Remove a value, so its default applies again
  rename  Change the label shown for a source
  remove  Remove a source
  help    Print this message or the help of the given subcommand(s)

Options:
      --config <PATH>
          The config file; default: ACTIVITY_LOG_CONFIG, else activity-log/config.toml in the OS config folder

  -h, --help
          Print help
```

## `activity-log sources add`

```text
Add a source, such as a GitLab account; asks for its values

Usage: activity-log sources add [OPTIONS] <KIND>

Arguments:
  <KIND>
          The kind of source

          [possible values: git, gitlab, github, jira, outlook, system, calendar, figma]

Options:
      --config <PATH>
          The config file; default: ACTIVITY_LOG_CONFIG, else activity-log/config.toml in the OS config folder

      --label <LABEL>
          Shown in lists and on entries; defaults to the kind's name

      --wsl <DISTRO>
          For git: a WSL distribution to read instead of this computer

  -h, --help
          Print help
```

## `activity-log sources set`

```text
Set a value, such as `sources set gitlab/work url https://…`; asks when no value is given, without echo for tokens

Usage: activity-log sources set [OPTIONS] <SOURCE> <FIELD> [VALUES]...

Arguments:
  <SOURCE>
          kind/name, or just the name when it is unique

  <FIELD>


  [VALUES]...


Options:
      --config <PATH>
          The config file; default: ACTIVITY_LOG_CONFIG, else activity-log/config.toml in the OS config folder

      --secret <VALUE|->
          The source's secret (a token) saved in the same edit, `-` to read it from standard input: a new address needs a sealed token entered again

  -h, --help
          Print help
```

## `activity-log sources unset`

```text
Remove a value, so its default applies again

Usage: activity-log sources unset [OPTIONS] <SOURCE> <FIELD>

Arguments:
  <SOURCE>


  <FIELD>


Options:
      --config <PATH>
          The config file; default: ACTIVITY_LOG_CONFIG, else activity-log/config.toml in the OS config folder

  -h, --help
          Print help
```

## `activity-log sources rename`

```text
Change the label shown for a source

Usage: activity-log sources rename [OPTIONS] <SOURCE> <LABEL>

Arguments:
  <SOURCE>


  <LABEL>


Options:
      --config <PATH>
          The config file; default: ACTIVITY_LOG_CONFIG, else activity-log/config.toml in the OS config folder

  -h, --help
          Print help
```

## `activity-log sources remove`

```text
Remove a source

Usage: activity-log sources remove [OPTIONS] <SOURCE>

Arguments:
  <SOURCE>


Options:
      --config <PATH>
          The config file; default: ACTIVITY_LOG_CONFIG, else activity-log/config.toml in the OS config folder

  -h, --help
          Print help
```

## `activity-log config`

```text
Show or edit the config file

Usage: activity-log config [OPTIONS] <COMMAND>

Commands:
  path         Print the config file's path
  edit         Edit the config file in $VISUAL or $EDITOR. The editor gets a private copy, which is saved when it changed and the file did not change meanwhile
  skip-import  Give up importing Activity Log 0.0.7's settings, which waits (for the keychain, or a file to be fixed): commands that write the settings then work again
  help         Print this message or the help of the given subcommand(s)

Options:
      --config <PATH>
          The config file; default: ACTIVITY_LOG_CONFIG, else activity-log/config.toml in the OS config folder

  -h, --help
          Print help
```

## `activity-log config path`

```text
Print the config file's path

Usage: activity-log config path [OPTIONS]

Options:
      --config <PATH>
          The config file; default: ACTIVITY_LOG_CONFIG, else activity-log/config.toml in the OS config folder

  -h, --help
          Print help
```

## `activity-log config edit`

```text
Edit the config file in $VISUAL or $EDITOR. The editor gets a private copy, which is saved when it changed and the file did not change meanwhile

Usage: activity-log config edit [OPTIONS]

Options:
      --config <PATH>
          The config file; default: ACTIVITY_LOG_CONFIG, else activity-log/config.toml in the OS config folder

  -h, --help
          Print help
```

## `activity-log config skip-import`

```text
Give up importing Activity Log 0.0.7's settings, which waits (for the keychain, or a file to be fixed): commands that write the settings then work again

Usage: activity-log config skip-import [OPTIONS]

Options:
      --config <PATH>
          The config file; default: ACTIVITY_LOG_CONFIG, else activity-log/config.toml in the OS config folder

  -h, --help
          Print help
```
