use std::{fs, path::Path};

use chrono::{DateTime, Days, NaiveDate, TimeZone, Utc};
use tempfile::{TempDir, tempdir};

use super::{collect_git, identity::own_commits};
use crate::{
    model::{CollectOptions, GitEntry, GitStash},
    provider::{connection::ConnectionLocation, git::GitConfig},
    tests::git_command,
};

/// Collects one local connection and keeps the user's commits, newest first, as the provider
/// does across its connections.
pub(super) async fn collect(
    options: &CollectOptions,
    config: &GitConfig,
) -> anyhow::Result<Vec<GitEntry>> {
    let commits = collect_git(options, config, ConnectionLocation::Local).await?;
    let (_, mut own, _) = own_commits(commits);
    own.sort_by(|a, b| {
        b.timestamp
            .cmp(&a.timestamp)
            .then_with(|| a.repo.cmp(&b.repo))
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(own)
}

/// Whole UTC days `since..=until`.
pub(super) fn options(since: &str, until: &str) -> CollectOptions {
    let day = |value: &str| NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap();
    CollectOptions {
        start: day(since).and_hms_opt(0, 0, 0).unwrap().and_utc(),
        end: (day(until) + Days::new(1))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc(),
    }
}

pub(super) fn utc_time(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(year, month, day, hour, minute, second)
        .single()
        .unwrap()
}

pub(super) fn init_repo() -> TempDir {
    let dir = tempdir().expect("tempdir");
    run_git(dir.path(), &["init"]);
    run_git(dir.path(), &["checkout", "-b", "main"]);
    run_git(dir.path(), &["config", "user.name", "Activity Log"]);
    dir
}

pub(super) fn set_repo_email(repo: &Path, email: &str) {
    run_git(repo, &["config", "user.email", email]);
}

pub(super) fn commit_file(
    repo: &Path,
    file_name: &str,
    contents: &str,
    subject: &str,
    body: Option<&str>,
    author_email: &str,
    when: DateTime<Utc>,
) {
    fs::write(repo.join(file_name), contents).expect("write file");
    run_git(repo, &["add", "."]);

    let mut args = vec!["commit", "-m", subject];
    if let Some(body) = body {
        args.push("-m");
        args.push(body);
    }

    run_git_with_env(
        repo,
        &args,
        &[
            ("GIT_AUTHOR_NAME", "Activity Log".to_string()),
            ("GIT_AUTHOR_EMAIL", author_email.to_string()),
            ("GIT_AUTHOR_DATE", git_time(when)),
            ("GIT_COMMITTER_NAME", "Activity Log".to_string()),
            ("GIT_COMMITTER_EMAIL", author_email.to_string()),
            ("GIT_COMMITTER_DATE", git_time(when)),
        ],
    );
}

pub(super) fn detach_head(repo: &Path) {
    run_git(repo, &["checkout", "--detach", "HEAD"]);
}

pub(super) fn git_time(value: DateTime<Utc>) -> String {
    value.format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

pub(super) fn run_git(repo: &Path, args: &[&str]) {
    run_git_with_env(repo, args, &[]);
}

pub(super) fn run_git_with_env(repo: &Path, args: &[&str], envs: &[(&str, String)]) {
    let mut command = git_command(repo);
    command.args(args);
    for (key, value) in envs {
        command.env(key, value);
    }

    let output = command.output().expect("run git");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Stashes the working tree's changes as `email` at `when`, with `args` after `git stash push`.
pub(super) fn stash_push(repo: &Path, args: &[&str], email: &str, when: DateTime<Utc>) {
    let mut all = vec!["stash", "push"];
    all.extend_from_slice(args);
    run_git_with_env(
        repo,
        &all,
        &[
            ("GIT_AUTHOR_EMAIL", email.to_string()),
            ("GIT_AUTHOR_DATE", git_time(when)),
            ("GIT_COMMITTER_EMAIL", email.to_string()),
            ("GIT_COMMITTER_DATE", git_time(when)),
        ],
    );
}

pub(super) fn git_output(repo: &Path, args: &[&str]) -> String {
    let output = git_command(repo).args(args).output().expect("run git");
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// A repository with one commit by `me@example.com` in March 2026, `base.txt`, on `main`.
pub(super) fn repo_with_base() -> (TempDir, String) {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    commit_file(
        repo.path(),
        "base.txt",
        "base",
        "Real commit",
        None,
        "me@example.com",
        utc_time(2026, 3, 5, 9, 0, 0),
    );
    let base = git_output(repo.path(), &["rev-parse", "HEAD"]);
    (repo, base)
}

pub(super) fn march() -> CollectOptions {
    options("2026-03-01", "2026-03-31")
}

pub(super) fn config_of(repo: &TempDir) -> GitConfig {
    GitConfig::with_dirs(vec![repo.path().to_path_buf()])
}

pub(super) fn stashes(entries: &[GitEntry]) -> Vec<(&str, &GitStash)> {
    entries
        .iter()
        .filter_map(|entry| match &entry.activity {
            crate::model::GitActivity::Stashed(stash) => Some((entry.id.as_str(), stash)),
            crate::model::GitActivity::Committed(_) => None,
        })
        .collect()
}

pub(super) fn commit_hashes(entries: &[GitEntry]) -> Vec<&str> {
    entries
        .iter()
        .filter_map(|entry| entry.commit().map(|commit| commit.hash.as_str()))
        .collect()
}

#[tokio::test]
async fn deduplicates_commits_reachable_from_multiple_refs() {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    commit_file(
        repo.path(),
        "note.txt",
        "note",
        "Tagged commit",
        None,
        "me@example.com",
        utc_time(2026, 3, 5, 9, 0, 0),
    );
    run_git(repo.path(), &["tag", "v1"]);
    run_git(repo.path(), &["branch", "copy"]);

    let entries = collect(
        &options("2026-03-01", "2026-03-31"),
        &GitConfig::with_dirs(vec![repo.path().to_path_buf()]),
    )
    .await
    .unwrap();

    assert_eq!(entries.len(), 1);
}

#[tokio::test]
async fn skips_invalid_repositories_but_keeps_collecting_valid_ones() {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    commit_file(
        repo.path(),
        "valid.txt",
        "valid",
        "Valid repo",
        None,
        "me@example.com",
        utc_time(2026, 3, 5, 9, 0, 0),
    );

    let invalid_root = tempdir().unwrap();
    fs::create_dir_all(invalid_root.path().join(".git")).unwrap();

    let entries = collect(
        &options("2026-03-01", "2026-03-31"),
        &GitConfig::with_dirs(vec![
            invalid_root.path().to_path_buf(),
            repo.path().to_path_buf(),
        ]),
    )
    .await
    .unwrap();

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].commit().unwrap().message, "Valid repo");
}

#[tokio::test]
async fn reads_a_repository_once_however_many_worktrees_it_has() {
    let root = tempdir().unwrap();
    let main = root.path().join("project");
    fs::create_dir_all(&main).unwrap();
    run_git(&main, &["init", "-b", "main"]);
    set_repo_email(&main, "me@example.com");
    commit_file(
        &main,
        "a.txt",
        "a",
        "Shared commit",
        None,
        "me@example.com",
        utc_time(2026, 3, 5, 9, 0, 0),
    );
    run_git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "../project-feature",
            "-b",
            "feature",
        ],
    );

    let entries = collect(
        &options("2026-03-01", "2026-03-31"),
        &GitConfig::with_dirs(vec![root.path().to_path_buf()]),
    )
    .await
    .unwrap();

    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].repo, "project");
    assert_eq!(entries[0].commit().unwrap().branch.as_deref(), Some("main"));

    let linked = root.path().join("project-feature");
    run_git(&main, &["config", "extensions.worktreeConfig", "true"]);
    run_git(
        &linked,
        &["config", "--worktree", "user.email", "linked@example.com"],
    );
    let config = GitConfig::with_dirs(vec![linked]);
    let read = super::collect_local_repos(&march(), &config, &Default::default()).unwrap();
    assert_eq!(read.repos.len(), 1);
    let history = &read.repos[0];
    assert_eq!(history.label, "project");
    assert_eq!(history.email.as_deref(), Some("linked@example.com"));
    assert_eq!(
        history.entries[0].commit().unwrap().branch.as_deref(),
        Some("feature")
    );
}

#[test]
fn shared_object_storage_does_not_merge_repositories_before_identity_matching() {
    let (repo, base) = repo_with_base();
    run_git(repo.path(), &["clone", "-q", "--shared", ".", "copy"]);
    let copy = repo.path().join("copy");
    set_repo_email(&copy, "copy@example.com");
    let config = GitConfig::with_dirs(vec![copy, repo.path().to_path_buf()]);
    let read = super::collect_local_repos(&march(), &config, &Default::default()).unwrap();

    assert_eq!(read.repos.len(), 2);
    assert_eq!(read.repos[0].email.as_deref(), Some("me@example.com"));
    assert_eq!(read.repos[1].email.as_deref(), Some("copy@example.com"));
    for history in read.repos {
        assert_eq!(commit_hashes(&history.entries), [base.as_str()]);
    }
}

#[test]
fn cancelled_history_and_stash_walks_return_stopped() {
    use std::sync::atomic::AtomicBool;

    let (repo, _) = repo_with_base();
    fs::write(repo.path().join("base.txt"), "aside").unwrap();
    stash_push(
        repo.path(),
        &[],
        "me@example.com",
        utc_time(2026, 3, 6, 9, 0, 0),
    );
    let opened = super::open_repo_strict(repo.path()).unwrap();
    let cancelled = AtomicBool::new(true);
    for result in [
        super::collect_repo_entries(
            &opened,
            "repo",
            &march(),
            &cancelled,
            &mut Default::default(),
        ),
        super::collect_stashes(&opened, "repo", &march(), &cancelled),
    ] {
        let error = result.unwrap_err();
        assert!(
            error.is::<crate::platform::blocking::Stopped>(),
            "{error:#}"
        );
    }
}
