use std::{fs, path::Path};

use chrono::{DateTime, Utc};

use crate::{
    collect::git::{
        collect_git, collect_local_repos,
        identity::own_commits,
        tests::{
            collect, commit_file, commit_hashes, config_of, detach_head, git_output, git_time,
            init_repo, march, options, repo_with_base, run_git, run_git_with_env, set_repo_email,
            stash_push, stashes, utc_time,
        },
    },
    provider::{connection::ConnectionLocation, git::GitConfig},
};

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
    let stack = stashes(&entries);
    assert_eq!(stack.len(), 1);
    assert_eq!(stack[0].0, stash);
    assert_eq!(stack[0].1.base, stashed_on);

    fs::write(repo.path().join("base.txt"), "another stash").unwrap();
    stash_push(
        repo.path(),
        &[],
        "me@example.com",
        utc_time(2026, 3, 8, 9, 0, 0),
    );
    let entries = collect(&march(), &config_of(&repo)).await.unwrap();
    assert_eq!(commit_hashes(&entries), [base.as_str()]);
    let stack = stashes(&entries);
    assert_eq!(stack.len(), 2);
    assert!(
        stack
            .iter()
            .any(|(id, item)| *id == stash && item.base == stashed_on)
    );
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
            collect_local_repos(&march(), &config_of(&repo), &Default::default())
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
        collect_local_repos(&march(), &config_of(&repo), &Default::default())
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

#[tokio::test]
async fn local_history_currently_misses_commits_reachable_only_from_detached_head() {
    let (repo, base) = repo_with_base();
    detach_head(repo.path());
    commit_file(
        repo.path(),
        "detached.txt",
        "only here",
        "Detached",
        None,
        "me@example.com",
        utc_time(2026, 3, 6, 9, 0, 0),
    );
    let entries = collect(&march(), &config_of(&repo)).await.unwrap();
    assert_eq!(commit_hashes(&entries), [base.as_str()]);
    assert_eq!(entries[0].commit().unwrap().branch, None);
}

#[tokio::test]
async fn non_tip_history_includes_the_cutoff_second_but_stops_before_it() {
    let repo = init_repo();
    set_repo_email(repo.path(), "me@example.com");
    let range = options("2026-03-10", "2026-03-10");
    for (message, recorded) in [
        ("Earlier", "2026-02-07T23:59:59+00:00"),
        ("At cutoff", "2026-02-08T00:00:00+00:00"),
        ("Tip", "2026-02-08T00:00:01+00:00"),
    ] {
        run_git_with_env(
            repo.path(),
            &["commit", "--allow-empty", "-m", message],
            &[
                ("GIT_AUTHOR_EMAIL", "me@example.com".into()),
                ("GIT_AUTHOR_DATE", "2026-03-10T09:00:00+05:30".into()),
                ("GIT_COMMITTER_DATE", recorded.into()),
            ],
        );
    }

    let entries = collect(&range, &config_of(&repo)).await.unwrap();
    let mut subjects = entries
        .iter()
        .map(|e| e.commit().unwrap().message.as_str())
        .collect::<Vec<_>>();
    subjects.sort_unstable();
    assert_eq!(subjects, ["At cutoff", "Tip"]);
    assert!(
        entries
            .iter()
            .all(|e| e.timestamp.as_str() == "2026-03-10T09:00:00+05:30")
    );
}

#[test]
fn malformed_and_dangling_refs_leave_the_valid_tip_and_share_one_count() {
    let (repo, base) = repo_with_base();
    let heads = repo.path().join(".git/refs/heads");
    fs::write(heads.join("bad"), "malformed\n").unwrap();
    fs::write(heads.join("dangling"), "ref: refs/heads/missing\n").unwrap();

    let opened = crate::collect::git::open_repo_strict(repo.path()).unwrap();
    let roots = super::walk_roots(&opened).unwrap();
    assert_eq!(roots.tips.len(), 1);
    assert_eq!(roots.tips[0].to_string(), base);
    assert_eq!(roots.skipped, 2);
    assert!(roots.unreadable.is_some());
}
