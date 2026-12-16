use std::{fs, path::Path};

use chrono::{DateTime, Days, NaiveDate, TimeZone, Utc};
use tempfile::{TempDir, tempdir};

use crate::{model::CollectOptions, provider::git::GitConfig, tests::git_command};

use super::{RepoCommits, RepoHistory, collect_git, own_commits};
use crate::{
    model::{GitEntry, GitStash},
    provider::connection::ConnectionLocation,
};

/// Collects one local connection and keeps the user's commits, newest first, as the provider
/// does across its connections.
async fn collect(options: &CollectOptions, config: &GitConfig) -> anyhow::Result<Vec<GitEntry>> {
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
fn options(since: &str, until: &str) -> CollectOptions {
    let day = |value: &str| NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap();
    CollectOptions {
        start: day(since).and_hms_opt(0, 0, 0).unwrap().and_utc(),
        end: (day(until) + Days::new(1))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc(),
    }
}

fn utc_time(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(year, month, day, hour, minute, second)
        .single()
        .unwrap()
}

fn init_repo() -> TempDir {
    let dir = tempdir().expect("tempdir");
    run_git(dir.path(), &["init"]);
    run_git(dir.path(), &["checkout", "-b", "main"]);
    run_git(dir.path(), &["config", "user.name", "Activity Log"]);
    dir
}

fn set_repo_email(repo: &Path, email: &str) {
    run_git(repo, &["config", "user.email", email]);
}

fn commit_file(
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

fn detach_head(repo: &Path) {
    run_git(repo, &["checkout", "--detach", "HEAD"]);
}

fn git_time(value: DateTime<Utc>) -> String {
    value.format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

fn run_git(repo: &Path, args: &[&str]) {
    run_git_with_env(repo, args, &[]);
}

fn run_git_with_env(repo: &Path, args: &[&str], envs: &[(&str, String)]) {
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

#[tokio::test]
async fn collects_matching_commits_and_only_sets_branch_on_head_commit() {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    commit_file(
        repo.path(),
        "first.txt",
        "first",
        "First subject",
        Some("First body"),
        "me@example.com",
        utc_time(2026, 3, 5, 9, 0, 0),
    );
    commit_file(
        repo.path(),
        "second.txt",
        "second",
        "Second subject",
        None,
        "me@example.com",
        utc_time(2026, 3, 6, 10, 30, 0),
    );

    let entries = collect(
        &options("2026-03-01", "2026-03-31"),
        &GitConfig::with_dirs(vec![repo.path().to_path_buf()]),
    )
    .await
    .unwrap();

    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].commit().unwrap().message, "Second subject");
    assert_eq!(entries[0].commit().unwrap().branch.as_deref(), Some("main"));
    assert_eq!(entries[1].commit().unwrap().message, "First subject");
    assert_eq!(entries[1].commit().unwrap().branch, None);
}

#[tokio::test]
async fn excludes_commits_with_non_matching_author_email() {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    commit_file(
        repo.path(),
        "note.txt",
        "note",
        "Other author",
        None,
        "other@example.com",
        utc_time(2026, 3, 5, 9, 0, 0),
    );

    let entries = collect(
        &options("2026-03-01", "2026-03-31"),
        &GitConfig::with_dirs(vec![repo.path().to_path_buf()]),
    )
    .await
    .unwrap();

    assert!(entries.is_empty());
}

#[tokio::test]
async fn repositories_without_user_email_match_the_emails_of_the_others() {
    let configured = init_repo();
    set_repo_email(configured.path(), "me@example.com");
    let unconfigured = init_repo();
    commit_file(
        unconfigured.path(),
        "note.txt",
        "note",
        "No config email",
        None,
        "Me@Example.com",
        utc_time(2026, 3, 5, 9, 0, 0),
    );
    commit_file(
        unconfigured.path(),
        "other.txt",
        "other",
        "Someone else",
        None,
        "other@example.com",
        utc_time(2026, 3, 5, 10, 0, 0),
    );

    let entries = collect(
        &options("2026-03-01", "2026-03-31"),
        &GitConfig::with_dirs(vec![
            configured.path().to_path_buf(),
            unconfigured.path().to_path_buf(),
        ]),
    )
    .await
    .unwrap();

    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.commit().unwrap().message.as_str())
            .collect::<Vec<_>>(),
        vec!["No config email"]
    );
}

fn entry(repo: &str, hash: &str, author: &str) -> GitEntry {
    GitEntry::new(
        repo.to_string(),
        hash.to_string(),
        hash.to_string(),
        author.to_string(),
        None,
        "2026-03-05T09:00:00+01:00".into(),
    )
}

fn history(label: &str, email: Option<&str>, commits: Vec<GitEntry>) -> RepoHistory {
    RepoHistory {
        label: label.to_string(),
        email: email.map(str::to_string),
        entries: commits,
    }
}

#[test]
fn own_commits_match_every_known_email_case_insensitively() {
    let (found, own, ignored) = own_commits(RepoCommits {
        omissions: Default::default(),
        repos: vec![
            history(
                "api",
                Some("Work@Example.com"),
                vec![
                    entry("api", "work", "work@example.com"),
                    entry("api", "private", "me@example.org"),
                    entry("api", "colleague", "colleague@example.com"),
                ],
            ),
            history(
                "NixOS:dotfiles",
                None,
                vec![entry("dotfiles", "dots", "ME@example.org")],
            ),
        ],
        identities: vec![" me@example.org ".to_string(), String::new()],
    });

    assert_eq!(
        own.iter()
            .map(|entry| entry.commit().unwrap().hash.as_str())
            .collect::<Vec<_>>(),
        vec!["work", "private", "dots"]
    );
    assert_eq!(
        found.identities.into_iter().collect::<Vec<_>>(),
        vec!["me@example.org", "work@example.com"]
    );
    assert_eq!(found.without_email, vec!["NixOS:dotfiles"]);
    assert_eq!(ignored, 1);
}

#[test]
fn own_commits_keep_nothing_without_any_identity() {
    let (found, own, ignored) = own_commits(RepoCommits {
        omissions: Default::default(),
        repos: vec![
            history("api", None, vec![entry("api", "a", "me@example.com")]),
            history("web", None, Vec::new()),
        ],
        identities: Vec::new(),
    });

    assert!(own.is_empty());
    assert!(found.identities.is_empty());
    assert_eq!(found.without_email, vec!["api", "web"]);
    assert_eq!(ignored, 1);
}

#[tokio::test]
async fn detached_head_yields_empty_branch() {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    commit_file(
        repo.path(),
        "note.txt",
        "note",
        "Detached commit",
        None,
        "me@example.com",
        utc_time(2026, 3, 5, 9, 0, 0),
    );
    detach_head(repo.path());

    let entries = collect(
        &options("2026-03-01", "2026-03-31"),
        &GitConfig::with_dirs(vec![repo.path().to_path_buf()]),
    )
    .await
    .unwrap();

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].commit().unwrap().branch, None);
}

#[tokio::test]
async fn commit_message_uses_subject_only() {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    commit_file(
        repo.path(),
        "note.txt",
        "note",
        "Subject line",
        Some("Body paragraph"),
        "me@example.com",
        utc_time(2026, 3, 5, 9, 0, 0),
    );

    let entries = collect(
        &options("2026-03-01", "2026-03-31"),
        &GitConfig::with_dirs(vec![repo.path().to_path_buf()]),
    )
    .await
    .unwrap();

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].commit().unwrap().message, "Subject line");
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
async fn includes_commits_on_date_window_boundaries_and_excludes_outside() {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    commit_file(
        repo.path(),
        "before.txt",
        "before",
        "Before window",
        None,
        "me@example.com",
        utc_time(2026, 3, 9, 23, 59, 59),
    );
    commit_file(
        repo.path(),
        "start.txt",
        "start",
        "At start",
        None,
        "me@example.com",
        utc_time(2026, 3, 10, 0, 0, 0),
    );
    commit_file(
        repo.path(),
        "end.txt",
        "end",
        "At end",
        None,
        "me@example.com",
        utc_time(2026, 3, 11, 23, 59, 59),
    );
    commit_file(
        repo.path(),
        "after.txt",
        "after",
        "After window",
        None,
        "me@example.com",
        utc_time(2026, 3, 12, 0, 0, 0),
    );

    let entries = collect(
        &options("2026-03-10", "2026-03-11"),
        &GitConfig::with_dirs(vec![repo.path().to_path_buf()]),
    )
    .await
    .unwrap();

    let messages = entries
        .iter()
        .map(|entry| entry.commit().unwrap().message.as_str())
        .collect::<Vec<_>>();
    assert_eq!(messages, vec!["At end", "At start"]);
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
}

/// Folders that each look like a repository, for the walk.
fn folders_with_repos(count: usize) -> TempDir {
    let root = tempdir().unwrap();
    for index in 0..count {
        fs::create_dir_all(root.path().join(format!("group/repo-{index}/.git"))).unwrap();
    }
    root
}

#[test]
fn a_walk_ends_once_it_is_cancelled() {
    use std::{
        ops::ControlFlow,
        sync::atomic::{AtomicBool, Ordering},
    };

    let root = folders_with_repos(20);
    let cancelled = AtomicBool::new(false);
    let mut visited = 0;

    let walked = super::visit_git_dir_input(root.path(), None, &cancelled, &mut |_| {
        visited += 1;
        // The run is stopped while the walk is at its second repository.
        if visited == 2 {
            cancelled.store(true, Ordering::Relaxed);
        }
        ControlFlow::Continue(())
    });

    assert!(walked.is_break());
    assert_eq!(visited, 2);
}

#[tokio::test]
async fn a_cancelled_local_collection_reads_no_repository() {
    use std::sync::atomic::AtomicBool;

    let root = folders_with_repos(3);
    let config = GitConfig {
        dirs: Some(vec![root.path().to_path_buf()]),
    };

    let error = super::collect_local_repos(
        &options("2026-03-01", "2026-03-31"),
        &config,
        &AtomicBool::new(true),
    )
    .unwrap_err();

    assert!(
        error.is::<crate::platform::blocking::Stopped>(),
        "{error:#}"
    );
}

/// A commit recorded before it was authored (a clock off, a rebase that keeps the dates), and
/// one in the range that only a commit recorded before the range leads to: both are work of
/// the range. History is pruned by commit time, so it is read with a margin before the range.
#[tokio::test]
async fn finds_authored_work_whose_commit_time_is_before_the_range() {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    let commit_at =
        |file: &str, subject: &str, authored: DateTime<Utc>, committed: DateTime<Utc>| {
            fs::write(repo.path().join(file), subject).unwrap();
            run_git(repo.path(), &["add", "."]);
            run_git_with_env(
                repo.path(),
                &["commit", "-m", subject],
                &[
                    ("GIT_AUTHOR_EMAIL", "me@example.com".to_string()),
                    ("GIT_AUTHOR_DATE", git_time(authored)),
                    ("GIT_COMMITTER_EMAIL", "me@example.com".to_string()),
                    ("GIT_COMMITTER_DATE", git_time(committed)),
                ],
            );
        };
    commit_at(
        "a.txt",
        "In the range",
        utc_time(2026, 3, 10, 9, 0, 0),
        utc_time(2026, 3, 10, 9, 0, 0),
    );
    // Its child, the branch's tip, was recorded with an older date.
    commit_at(
        "b.txt",
        "Recorded early",
        utc_time(2026, 3, 11, 9, 0, 0),
        utc_time(2026, 3, 1, 9, 0, 0),
    );

    let config = GitConfig::with_dirs(vec![repo.path().to_path_buf()]);
    let entries = collect(&options("2026-03-10", "2026-03-12"), &config)
        .await
        .unwrap();

    let subjects = entries
        .iter()
        .map(|entry| entry.commit().unwrap().message.as_str())
        .collect::<Vec<_>>();
    assert_eq!(subjects, ["Recorded early", "In the range"]);
}

/// A branch tip recorded long before the range (more than the margin) still leads to the
/// commits behind it, and counts by its own author time.
#[tokio::test]
async fn a_tip_recorded_long_before_the_range_still_leads_to_its_history() {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    for (file, subject, authored, committed) in [
        (
            "a.txt",
            "Parent in the range",
            utc_time(2026, 3, 10, 9, 0, 0),
            utc_time(2026, 3, 10, 9, 0, 0),
        ),
        (
            "b.txt",
            "Tip recorded in February",
            utc_time(2026, 3, 11, 9, 0, 0),
            utc_time(2026, 2, 1, 9, 0, 0),
        ),
    ] {
        fs::write(repo.path().join(file), subject).unwrap();
        run_git(repo.path(), &["add", "."]);
        run_git_with_env(
            repo.path(),
            &["commit", "-m", subject],
            &[
                ("GIT_AUTHOR_EMAIL", "me@example.com".to_string()),
                ("GIT_AUTHOR_DATE", git_time(authored)),
                ("GIT_COMMITTER_EMAIL", "me@example.com".to_string()),
                ("GIT_COMMITTER_DATE", git_time(committed)),
            ],
        );
    }

    let config = GitConfig::with_dirs(vec![repo.path().to_path_buf()]);
    let entries = collect(&options("2026-03-10", "2026-03-12"), &config)
        .await
        .unwrap();

    let subjects = entries
        .iter()
        .map(|entry| entry.commit().unwrap().message.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        subjects,
        ["Tip recorded in February", "Parent in the range"]
    );
}

/// Stashes the working tree's changes as `email` at `when`, with `args` after `git stash push`.
fn stash_push(repo: &Path, args: &[&str], email: &str, when: DateTime<Utc>) {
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

fn git_output(repo: &Path, args: &[&str]) -> String {
    let output = git_command(repo).args(args).output().expect("run git");
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// A repository with one commit by `me@example.com` in March 2026, `base.txt`, on `main`.
fn repo_with_base() -> (TempDir, String) {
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

fn march() -> CollectOptions {
    options("2026-03-01", "2026-03-31")
}

fn config_of(repo: &TempDir) -> GitConfig {
    GitConfig::with_dirs(vec![repo.path().to_path_buf()])
}

fn stashes(entries: &[GitEntry]) -> Vec<(&str, &GitStash)> {
    entries
        .iter()
        .filter_map(|entry| match &entry.activity {
            crate::model::GitActivity::Stashed(stash) => Some((entry.id.as_str(), stash)),
            crate::model::GitActivity::Committed(_) => None,
        })
        .collect()
}

fn commit_hashes(entries: &[GitEntry]) -> Vec<&str> {
    entries
        .iter()
        .filter_map(|entry| entry.commit().map(|commit| commit.hash.as_str()))
        .collect()
}

#[tokio::test]
async fn a_live_stash_is_one_stash_entry_and_no_commit() {
    for untracked in [false, true] {
        let (repo, base) = repo_with_base();
        fs::write(repo.path().join("base.txt"), "changed").unwrap();
        let mut args = vec!["-m", "WIP probe"];
        if untracked {
            fs::write(repo.path().join("new.txt"), "new").unwrap();
            args.push("-u");
        }
        let when = utc_time(2026, 3, 7, 12, 0, 0);
        stash_push(repo.path(), &args, "me@example.com", when);
        let stash_commit = git_output(repo.path(), &["rev-parse", "refs/stash"]);

        let entries = collect(&march(), &config_of(&repo)).await.unwrap();

        assert_eq!(
            commit_hashes(&entries),
            vec![base.as_str()],
            "untracked: {untracked}"
        );
        let stashes = stashes(&entries);
        assert_eq!(stashes.len(), 1);
        let (id, stash) = stashes[0];
        assert_eq!(id, stash_commit);
        assert_eq!(stash.message.as_deref(), Some("On main: WIP probe"));
        assert_eq!(stash.base, base);
        let entry = entries.iter().find(|entry| entry.id == id).unwrap();
        assert_eq!(entry.timestamp.utc(), when);
        assert_eq!(
            entry.repo,
            repo.path().file_name().unwrap().to_str().unwrap()
        );
    }
}

#[tokio::test]
async fn every_live_stash_is_read_not_only_the_top() {
    let (repo, _) = repo_with_base();
    for (day, contents) in [(6, "one"), (7, "two"), (8, "three")] {
        fs::write(repo.path().join("base.txt"), contents).unwrap();
        stash_push(
            repo.path(),
            &[],
            "me@example.com",
            utc_time(2026, 3, day, 9, 0, 0),
        );
    }
    let listed = git_output(repo.path(), &["stash", "list", "--format=%H"]);

    let entries = collect(&march(), &config_of(&repo)).await.unwrap();

    let mut ids = stashes(&entries)
        .into_iter()
        .map(|(id, _)| id.to_string())
        .collect::<Vec<_>>();
    let mut expected = listed.lines().map(str::to_string).collect::<Vec<_>>();
    ids.sort();
    expected.sort();
    assert_eq!(ids, expected);
    assert_eq!(ids.len(), 3);
    assert_eq!(commit_hashes(&entries).len(), 1);
}

#[tokio::test]
async fn a_stash_keeps_its_subject_as_git_wrote_it() {
    let (repo, _) = repo_with_base();
    fs::write(repo.path().join("base.txt"), "on main").unwrap();
    stash_push(
        repo.path(),
        &[],
        "me@example.com",
        utc_time(2026, 3, 6, 9, 0, 0),
    );
    detach_head(repo.path());
    fs::write(repo.path().join("base.txt"), "detached").unwrap();
    stash_push(
        repo.path(),
        &["-m", "detached"],
        "me@example.com",
        utc_time(2026, 3, 7, 9, 0, 0),
    );
    // A subject that looks like git's own but names no branch it was made on.
    let note = git_output(repo.path(), &["rev-parse", "stash@{1}"]);
    run_git(repo.path(), &["stash", "drop", "stash@{1}"]);
    run_git(
        repo.path(),
        &[
            "stash",
            "store",
            "-m",
            "WIP on nonexistent: keep my note",
            &note,
        ],
    );

    let entries = collect(&march(), &config_of(&repo)).await.unwrap();

    let mut messages = stashes(&entries)
        .into_iter()
        .map(|(_, stash)| stash.message.clone().unwrap())
        .collect::<Vec<_>>();
    messages.sort();
    assert_eq!(
        messages,
        vec![
            "On (no branch): detached".to_string(),
            "WIP on nonexistent: keep my note".to_string(),
        ]
    );
}

#[tokio::test]
async fn a_stash_is_dated_when_it_was_made_and_kept_by_the_range() {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    commit_file(
        repo.path(),
        "base.txt",
        "base",
        "Old base",
        None,
        "me@example.com",
        utc_time(2020, 1, 1, 0, 0, 0),
    );
    fs::write(repo.path().join("base.txt"), "in range").unwrap();
    stash_push(
        repo.path(),
        &[],
        "me@example.com",
        utc_time(2026, 3, 10, 8, 0, 0),
    );
    fs::write(repo.path().join("base.txt"), "after").unwrap();
    stash_push(
        repo.path(),
        &[],
        "me@example.com",
        utc_time(2026, 4, 2, 8, 0, 0),
    );

    let entries = collect(&march(), &config_of(&repo)).await.unwrap();

    assert_eq!(entries.len(), 1);
    assert!(entries[0].commit().is_none());
    assert_eq!(entries[0].timestamp.utc(), utc_time(2026, 3, 10, 8, 0, 0));
}

#[tokio::test]
async fn a_dropped_or_popped_stash_leaves_nothing() {
    let (repo, _) = repo_with_base();
    for (day, contents) in [(6, "one"), (7, "two"), (8, "three")] {
        fs::write(repo.path().join("base.txt"), contents).unwrap();
        stash_push(
            repo.path(),
            &[],
            "me@example.com",
            utc_time(2026, 3, day, 9, 0, 0),
        );
    }
    run_git(repo.path(), &["stash", "drop", "stash@{1}"]);
    run_git(repo.path(), &["stash", "pop"]);
    let left = git_output(repo.path(), &["rev-parse", "refs/stash"]);

    let entries = collect(&march(), &config_of(&repo)).await.unwrap();

    assert_eq!(
        stashes(&entries)
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>(),
        vec![left.as_str()]
    );
    assert_eq!(commit_hashes(&entries).len(), 1);
}

#[tokio::test]
async fn a_stash_by_another_author_is_not_the_users() {
    let (repo, _) = repo_with_base();
    fs::write(repo.path().join("base.txt"), "theirs").unwrap();
    stash_push(
        repo.path(),
        &[],
        "other@example.com",
        utc_time(2026, 3, 6, 9, 0, 0),
    );

    let entries = collect(&march(), &config_of(&repo)).await.unwrap();

    assert!(stashes(&entries).is_empty());
    assert_eq!(commit_hashes(&entries).len(), 1);
}

/// Neither `refs/stash` nor a ref under it is history: their commits are a stash's own.
#[tokio::test]
async fn refs_of_the_stash_are_no_history() {
    let (repo, base) = repo_with_base();
    fs::write(repo.path().join("base.txt"), "kept aside").unwrap();
    stash_push(
        repo.path(),
        &[],
        "me@example.com",
        utc_time(2026, 3, 6, 9, 0, 0),
    );
    let stash = git_output(repo.path(), &["rev-parse", "refs/stash"]);
    run_git(repo.path(), &["stash", "clear"]);
    run_git(repo.path(), &["update-ref", "refs/stash/backup", &stash]);

    let read = collect_git(&march(), &config_of(&repo), ConnectionLocation::Local)
        .await
        .unwrap();
    assert!(read.omissions.0.is_empty());
    let (_, entries, _) = own_commits(read);
    assert_eq!(commit_hashes(&entries), vec![base.as_str()]);
    assert!(stashes(&entries).is_empty());
}

/// A reflog line longer than gix's 4 KiB backward-reading buffer still reads every stash.
#[tokio::test]
async fn a_long_stash_message_does_not_hide_the_others() {
    let (repo, _) = repo_with_base();
    fs::write(repo.path().join("base.txt"), "first").unwrap();
    stash_push(
        repo.path(),
        &[],
        "me@example.com",
        utc_time(2026, 3, 6, 9, 0, 0),
    );
    let long = "x".repeat(5000);
    fs::write(repo.path().join("base.txt"), "second").unwrap();
    stash_push(
        repo.path(),
        &["-m", &long],
        "me@example.com",
        utc_time(2026, 3, 7, 9, 0, 0),
    );
    fs::write(repo.path().join("base.txt"), "third").unwrap();
    stash_push(
        repo.path(),
        &[],
        "me@example.com",
        utc_time(2026, 3, 8, 9, 0, 0),
    );

    let entries = collect(&march(), &config_of(&repo)).await.unwrap();

    assert_eq!(stashes(&entries).len(), 3);
}

/// Stashes that cannot be read cost the repository's commits nothing.
#[tokio::test]
async fn an_unreadable_stash_keeps_the_commits() {
    let (repo, base) = repo_with_base();
    fs::write(repo.path().join("base.txt"), "aside").unwrap();
    stash_push(
        repo.path(),
        &[],
        "me@example.com",
        utc_time(2026, 3, 6, 9, 0, 0),
    );
    // A reflog line naming an object the repository does not have.
    let reflog = repo.path().join(".git/logs/refs/stash");
    let mut lines = fs::read_to_string(&reflog).unwrap();
    let missing = "0123456789abcdef0123456789abcdef01234567";
    let first = lines.lines().next().unwrap().to_string();
    let mut fields = first.splitn(3, ' ').map(str::to_string).collect::<Vec<_>>();
    fields[1] = missing.to_string();
    lines.push_str(&fields.join(" "));
    lines.push('\n');
    fs::write(&reflog, lines).unwrap();

    let read = collect_git(&march(), &config_of(&repo), ConnectionLocation::Local)
        .await
        .unwrap();
    assert_eq!(
        read.omissions.0[&march().start.date_naive()],
        [crate::model::IncompleteReason::Unreadable].into()
    );
    let (_, entries, _) = own_commits(read);
    assert_eq!(commit_hashes(&entries), vec![base.as_str()]);
    assert!(stashes(&entries).is_empty());
}

/// What a stash was made on is history, also once no branch holds it; only the stash's own
/// commits (its work in progress, index and untracked files) are not.
#[tokio::test]
async fn what_a_stash_was_made_on_stays_in_history_without_a_branch() {
    let (repo, base) = repo_with_base();
    run_git(repo.path(), &["checkout", "-b", "topic"]);
    commit_file(
        repo.path(),
        "topic.txt",
        "topic",
        "stash-only base",
        None,
        "me@example.com",
        utc_time(2026, 3, 6, 9, 0, 0),
    );
    let stashed_on = git_output(repo.path(), &["rev-parse", "HEAD"]);
    fs::write(repo.path().join("topic.txt"), "aside").unwrap();
    fs::write(repo.path().join("new.txt"), "untracked").unwrap();
    stash_push(
        repo.path(),
        &["-u"],
        "me@example.com",
        utc_time(2026, 3, 7, 9, 0, 0),
    );
    run_git(repo.path(), &["checkout", "main"]);
    run_git(repo.path(), &["branch", "-D", "topic"]);
    let stash = git_output(repo.path(), &["rev-parse", "refs/stash"]);
    let synthetic = [
        stash.clone(),
        git_output(repo.path(), &["rev-parse", "refs/stash^2"]),
        git_output(repo.path(), &["rev-parse", "refs/stash^3"]),
    ];

    let entries = collect(&march(), &config_of(&repo)).await.unwrap();

    let mut commits = commit_hashes(&entries);
    commits.sort();
    let mut expected = vec![base.as_str(), stashed_on.as_str()];
    expected.sort();
    assert_eq!(commits, expected);
    assert!(synthetic.iter().all(|id| !commits.contains(&id.as_str())));
    let stashes = stashes(&entries);
    assert_eq!(stashes.len(), 1);
    assert_eq!(stashes[0].0, stash);
    assert_eq!(stashes[0].1.base, stashed_on);
}

/// A stash ref that cannot be read or peeled costs the repository's history nothing, and says so.
#[test]
fn a_broken_stash_ref_keeps_the_history() {
    use crate::{diagnostics, model::ConnectionId, model::Source};

    for (name, contents) in [
        ("dangling", "ref: refs/heads/nonexistent\n"),
        ("malformed", "not an object id\n"),
    ] {
        let (repo, base) = repo_with_base();
        fs::write(repo.path().join(".git/refs/stash"), contents).unwrap();
        let scope = ConnectionId::new(Source::Git, format!("broken-stash-{name}"));
        let read = diagnostics::in_connection_sync(Some(scope), || {
            super::collect_local_repos(&march(), &config_of(&repo), &Default::default())
        })
        .unwrap();

        assert_eq!(
            read.omissions.0[&march().start.date_naive()],
            [crate::model::IncompleteReason::Unreadable].into()
        );
        let entries = read
            .repos
            .into_iter()
            .flat_map(|repo| repo.entries)
            .collect::<Vec<_>>();
        assert_eq!(commit_hashes(&entries), vec![base.as_str()], "{name}");
        assert!(stashes(&entries).is_empty(), "{name}");
        assert!(
            diagnostics::entries()
                .iter()
                .any(|entry| entry.scope == format!("git/broken-stash-{name}")
                    && entry.level == crate::model::LogLevel::Warn),
            "{name}: a warning"
        );
    }
}

/// The stack is the stash's reflog (`git stash list`): a stash ref whose reflog is gone has no
/// stash on it.
#[tokio::test]
async fn a_stash_ref_without_its_reflog_has_no_stash() {
    let (repo, base) = repo_with_base();
    fs::write(repo.path().join("base.txt"), "aside").unwrap();
    stash_push(
        repo.path(),
        &[],
        "me@example.com",
        utc_time(2026, 3, 6, 9, 0, 0),
    );
    let note = git_output(repo.path(), &["rev-parse", "refs/stash"]);
    run_git(repo.path(), &["stash", "drop"]);
    run_git(
        repo.path(),
        &["stash", "store", "-m", "my own subject", &note],
    );
    run_git(
        repo.path(),
        &[
            "reflog",
            "expire",
            "--expire=now",
            "--expire-unreachable=now",
            "refs/stash",
        ],
    );
    assert_eq!(git_output(repo.path(), &["stash", "list"]), "");
    assert_eq!(git_output(repo.path(), &["rev-parse", "refs/stash"]), note);

    let entries = collect(&march(), &config_of(&repo)).await.unwrap();

    assert!(stashes(&entries).is_empty());
    assert_eq!(commit_hashes(&entries), vec![base.as_str()]);
}

/// Removes the loose object `id` from `repo`, as a shallow or partial clone lacks one.
fn remove_object(repo: &Path, id: &str) {
    let path = repo.join(".git/objects").join(&id[..2]).join(&id[2..]);
    fs::remove_file(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
}

/// A stash made on a commit the repository no longer has (a shallow or partial clone) costs the
/// rest of the history nothing, and says so once.
#[test]
fn a_stash_whose_base_is_gone_keeps_the_history() {
    use crate::{
        diagnostics,
        model::{ConnectionId, LogLevel, Source},
    };

    let (repo, base) = repo_with_base();
    run_git(repo.path(), &["checkout", "-b", "topic"]);
    commit_file(
        repo.path(),
        "topic.txt",
        "topic",
        "stash-only base",
        None,
        "me@example.com",
        utc_time(2026, 3, 6, 9, 0, 0),
    );
    let gone = git_output(repo.path(), &["rev-parse", "HEAD"]);
    fs::write(repo.path().join("topic.txt"), "aside").unwrap();
    stash_push(
        repo.path(),
        &[],
        "me@example.com",
        utc_time(2026, 3, 7, 9, 0, 0),
    );
    run_git(repo.path(), &["checkout", "main"]);
    run_git(repo.path(), &["branch", "-D", "topic"]);
    remove_object(repo.path(), &gone);

    let scope = ConnectionId::new(Source::Git, "stash-base-gone");
    let read = diagnostics::in_connection_sync(Some(scope), || {
        super::collect_local_repos(&march(), &config_of(&repo), &Default::default())
    })
    .unwrap();
    assert_eq!(
        read.omissions.0[&march().start.date_naive()],
        [crate::model::IncompleteReason::Unreadable].into()
    );
    let entries = read
        .repos
        .into_iter()
        .flat_map(|repo| repo.entries)
        .collect::<Vec<_>>();

    assert_eq!(commit_hashes(&entries), vec![base.as_str()]);
    let stashes = stashes(&entries);
    assert_eq!(stashes.len(), 1);
    assert_eq!(stashes[0].1.base, gone);
    let warnings = diagnostics::entries()
        .into_iter()
        .filter(|entry| entry.scope == "git/stash-base-gone" && entry.level == LogLevel::Warn)
        .count();
    assert_eq!(warnings, 1);
}

/// A symbolic ref that leads to the stash (`refs/remotes/origin/stash` → `refs/stash`, or
/// through another such ref) is the stash: its commits are no history either.
#[tokio::test]
async fn a_ref_that_leads_to_the_stash_is_no_history() {
    let (repo, base) = repo_with_base();
    fs::write(repo.path().join("base.txt"), "aside").unwrap();
    fs::write(repo.path().join("new.txt"), "untracked").unwrap();
    stash_push(
        repo.path(),
        &["-u"],
        "me@example.com",
        utc_time(2026, 3, 6, 9, 0, 0),
    );
    run_git(
        repo.path(),
        &["symbolic-ref", "refs/remotes/origin/stash", "refs/stash"],
    );
    run_git(
        repo.path(),
        &[
            "symbolic-ref",
            "refs/aliases/stash",
            "refs/remotes/origin/stash",
        ],
    );

    let entries = collect(&march(), &config_of(&repo)).await.unwrap();

    assert_eq!(commit_hashes(&entries), vec![base.as_str()]);
    assert_eq!(stashes(&entries).len(), 1);
}
