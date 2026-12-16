use std::{env, fmt::Write, fs, io, path::Path};

use anyhow::{Context, ensure};
use clap::{ColorChoice, Command, CommandFactory, Parser, error::ErrorKind};

use crate::Cli;

const REFERENCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/reference.md");

fn render() -> String {
    let mut root = Cli::command()
        .name("activity-log")
        .bin_name("activity-log")
        .color(ColorChoice::Never)
        .term_width(0);
    // Build once so nested usage includes the invocation path and inherited options.
    root.build();
    let mut page = String::from(
        "# CLI reference\n\nGenerated from Clap. Run `pnpm cli:reference:generate` to update it.\n",
    );
    append_help(&mut root, &mut page);
    page
}

fn append_help(command: &mut Command, page: &mut String) {
    let name = command.get_bin_name().expect("built command");
    writeln!(page, "\n## `{name}`\n\n```text").unwrap();
    for line in command.render_long_help().to_string().trim_end().lines() {
        writeln!(page, "{}", line.trim_end()).unwrap();
    }
    writeln!(page, "```").unwrap();
    for child in command.get_subcommands_mut() {
        if !child.is_hide_set() && child.get_name() != "help" {
            append_help(child, page);
        }
    }
}

#[test]
#[ignore = "pnpm cli:reference:generate"]
fn generate() {
    // Even --include-ignored with an inherited opt-in must never write the checkout.
    if env::var_os("WRITE_CLI_REFERENCE").is_none() {
        return;
    }
    assert_eq!(env::var("WRITE_CLI_REFERENCE").as_deref(), Ok("1"));
    let exact = ["--ignored", "--exact", "tests::reference::generate"];
    assert!(
        env::args().skip(1).eq(exact),
        "run pnpm cli:reference:generate"
    );
    fs::write(REFERENCE, render()).unwrap();
}

fn is_current(path: &Path) -> io::Result<bool> {
    Ok(fs::read(path)? == render().as_bytes())
}

#[test]
fn reference_matches_clap() {
    assert!(
        is_current(Path::new(REFERENCE))
            .expect("cannot read cli/reference.md, run pnpm cli:reference:generate"),
        "cli/reference.md is stale, run pnpm cli:reference:generate"
    );
}

#[test]
fn checking_neither_creates_nor_repairs_the_reference() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("reference.md");
    let missing = is_current(&path).unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    assert!(!path.try_exists().unwrap());

    fs::write(&path, "stale").unwrap();
    assert!(!is_current(&path).unwrap());
    assert_eq!(fs::read(&path).unwrap(), b"stale");
}

// One literal argv per line. Quoting, expansion and pipes would need a shell.
fn literal(line: &str) -> bool {
    line.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b" \t-_./:=".contains(&b))
}

fn check_examples(guide: &str) -> anyhow::Result<()> {
    let mut in_shell = false;
    let mut examples = 0;
    for (index, line) in guide.lines().enumerate() {
        let line = line.trim();
        let number = index + 1;
        if line.starts_with("```") {
            ensure!(!in_shell || line == "```", "unclosed sh fence at {number}");
            in_shell = line == "```sh";
            continue;
        }
        let argv = line.split_ascii_whitespace();
        let Some(program) = argv.clone().next() else {
            continue;
        };
        if !in_shell && program != "activity-log" {
            continue;
        }
        ensure!(
            in_shell && program == "activity-log" && literal(line),
            "cli/README.md line {number} needs a literal activity-log command in a sh fence"
        );
        if let Err(error) = Cli::try_parse_from(argv)
            && !matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            )
        {
            return Err(error).with_context(|| format!("cli/README.md line {number}"));
        }
        examples += 1;
    }
    ensure!(!in_shell, "unclosed sh fence in cli/README.md");
    ensure!(
        examples > 0,
        "missing activity-log examples in cli/README.md"
    );
    Ok(())
}

#[test]
fn guide_examples_parse() {
    check_examples(include_str!("../../README.md")).unwrap();
}

#[test]
fn examples_require_literal_commands_that_clap_accepts() {
    check_examples("```sh\nactivity-log sources add git\nactivity-log --help\n```").unwrap();
    let invalid = "```sh\nactivity-log sources\nactivity-log --range never\n```";
    let error = check_examples(invalid).unwrap_err();
    assert_eq!(
        error.downcast_ref::<clap::Error>().unwrap().kind(),
        ErrorKind::InvalidValue
    );
    for guide in [
        "",
        "```sh\nactivity-log --range week",
        "```sh\nactivity-log sources set git/work dirs a | b\n```",
        "```sh\nother-command --help\n```",
        "```sh\nactivity-log sources\n```\n```bash\nactivity-log --bad\n```",
    ] {
        assert!(check_examples(guide).is_err(), "{guide}");
    }
}
