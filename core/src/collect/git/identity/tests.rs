use super::{own_commits, repo_user_email};
use crate::{
    collect::git::{
        RepoCommits, RepoHistory, open_repo_strict,
        tests::{collect, commit_file, init_repo, options, run_git, set_repo_email, utc_time},
    },
    model::GitEntry,
    provider::git::GitConfig,
};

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

#[test]
fn repository_email_trims_the_last_user_value_and_ignores_author_overrides() {
    let repo = init_repo();
    run_git(
        repo.path(),
        &["config", "author.email", "other@example.com"],
    );
    set_repo_email(repo.path(), "first@example.com");
    run_git(
        repo.path(),
        &["config", "--add", "user.email", "  Me@Example.com  "],
    );
    let opened = open_repo_strict(repo.path()).unwrap();
    assert_eq!(repo_user_email(&opened).as_deref(), Some("Me@Example.com"));

    run_git(repo.path(), &["config", "--add", "user.email", "   "]);
    let reopened = open_repo_strict(repo.path()).unwrap();
    assert_eq!(repo_user_email(&reopened), None);
}
