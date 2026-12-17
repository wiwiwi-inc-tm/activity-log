use std::fs;

use tempfile::{TempDir, tempdir};

use super::resolve_git_repos_from_roots;
use crate::{
    collect::git::{collect_local_repos, tests::options},
    provider::git::GitConfig,
};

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

    let error = collect_local_repos(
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

#[test]
fn discovery_stops_at_a_repository_unless_its_child_is_also_requested() {
    let root = tempdir().unwrap();
    let outer = root.path().join("outer");
    let inner = outer.join("inner");
    fs::create_dir_all(outer.join(".git")).unwrap();
    fs::create_dir_all(inner.join(".git")).unwrap();

    assert_eq!(
        resolve_git_repos_from_roots(&[root.path().to_path_buf()]),
        std::slice::from_ref(&outer)
    );
    let overlapping = [inner.clone(), root.path().to_path_buf(), outer.clone()];
    assert_eq!(resolve_git_repos_from_roots(&overlapping), [outer, inner]);
}

#[test]
fn the_fourth_level_is_included_and_the_fifth_is_not() {
    let root = tempdir().unwrap();
    let fourth = root.path().join("a/b/c/repo");
    fs::create_dir_all(fourth.join(".git")).unwrap();
    fs::create_dir_all(root.path().join("a/b/c/d/repo/.git")).unwrap();

    assert_eq!(
        resolve_git_repos_from_roots(&[root.path().to_path_buf()]),
        [fourth]
    );
}
