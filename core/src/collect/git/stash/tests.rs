use std::fs;

use crate::{
    collect::git::{
        collect_git,
        identity::own_commits,
        tests::{
            collect, commit_file, commit_hashes, config_of, detach_head, git_output, init_repo,
            march, repo_with_base, run_git, set_repo_email, stash_push, stashes, utc_time,
        },
    },
    provider::connection::ConnectionLocation,
};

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

#[tokio::test]
async fn a_stash_stored_again_keeps_its_newest_message_once() {
    let (repo, _) = repo_with_base();
    for (day, contents) in [(6, "first"), (7, "second")] {
        fs::write(repo.path().join("base.txt"), contents).unwrap();
        stash_push(
            repo.path(),
            &[],
            "me@example.com",
            utc_time(2026, 3, day, 9, 0, 0),
        );
    }
    let first = git_output(repo.path(), &["rev-parse", "stash@{1}"]);
    run_git(
        repo.path(),
        &["stash", "store", "-m", "stored again", &first],
    );

    let entries = collect(&march(), &config_of(&repo)).await.unwrap();
    let stack = stashes(&entries);
    assert_eq!(stack.len(), 2);
    let (_, repeated) = stack.iter().find(|(id, _)| *id == first).unwrap();
    assert_eq!(repeated.message.as_deref(), Some("stored again"));
}
