use std::{
    collections::BTreeSet,
    fs,
    ops::ControlFlow,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Result, anyhow};
use gix::{Repository, open::Options as OpenOptions};

use crate::provider::git::{GitConfig, default_git_root};

#[cfg(test)]
mod tests;

/// Folders, wherever they are, that hold no repositories of the user's own but are expensive to
/// walk: dependencies, build output, tool caches and the trash. One that is a repository itself is
/// still read; the walk only does not go into it.
const SKIPPED_DIR_NAMES: &[&str] = &[
    "node_modules",
    "AppData",
    ".direnv",
    "target",
    ".cache",
    ".cargo",
    ".rustup",
    ".Trash",
];

/// Folders of the home folder that hold no repositories: the system's own (macOS `Library`,
/// deep and partly behind privacy prompts) and media.
const SKIPPED_HOME_DIRS: &[&str] = &[
    "Library",
    ".local/share",
    "Pictures",
    "Music",
    "Movies",
    "Videos",
];

/// A repository's name: the folder of its main worktree (`…/activity-log/.git` →
/// `activity-log`), or of a bare repository without the `.git` suffix.
pub(super) fn repo_label(common_dir: &Path) -> String {
    let dir = if common_dir.file_name().is_some_and(|name| name == ".git") {
        common_dir.parent().unwrap_or(common_dir)
    } else {
        common_dir
    };
    let name = dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    name.strip_suffix(".git").unwrap_or(name).to_string()
}

pub(crate) fn open_repo_strict(path: &Path) -> Result<Repository> {
    gix::open_opts(path, OpenOptions::default().bail_if_untrusted(true)).map_err(Into::into)
}

/// Local repositories: the configured folders (an empty list means none), or else the home
/// folder, found until `cancelled` is set.
pub(super) fn resolve_git_repos(
    config: &GitConfig,
    cancelled: &AtomicBool,
) -> Result<Vec<PathBuf>> {
    let home = default_git_root();
    Ok(resolve_git_repos_from_roots_until(
        &git_roots(config, home.clone())?,
        home.as_deref(),
        cancelled,
    ))
}

#[cfg(test)]
pub(crate) fn resolve_git_repos_with_home_root(
    config: &GitConfig,
    home_root: Option<PathBuf>,
) -> Result<Vec<PathBuf>> {
    let roots = git_roots(config, home_root.clone())?;
    Ok(resolve_git_repos_from_roots_until(
        &roots,
        home_root.as_deref(),
        &AtomicBool::new(false),
    ))
}

#[cfg(test)]
pub(crate) fn resolve_git_repos_from_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    resolve_git_repos_from_roots_until(roots, None, &AtomicBool::new(false))
}

/// The repositories under `roots`, found until `cancelled` is set; `home` is the user's home
/// folder, whose own system and media folders are not walked.
fn resolve_git_repos_from_roots_until(
    roots: &[PathBuf],
    home: Option<&Path>,
    cancelled: &AtomicBool,
) -> Vec<PathBuf> {
    let mut repos = BTreeSet::new();
    for root in roots {
        let found = visit_git_dir_input(root, home, cancelled, &mut |repo| {
            repos.insert(repo);
            ControlFlow::Continue(())
        });
        if found.is_break() {
            break;
        }
    }
    repos.into_iter().collect()
}

/// The folders a connection searches: its configured ones, or the home folder.
fn git_roots(config: &GitConfig, home_root: Option<PathBuf>) -> Result<Vec<PathBuf>> {
    match &config.dirs {
        Some(dirs) => Ok(dirs.clone()),
        None => home_root
            .map(|home| vec![home])
            .ok_or_else(|| anyhow!("Git home directory unavailable")),
    }
}

/// The first folder the connection searches that the OS refuses to list: where nothing found
/// means no permission, not no repositories.
pub(crate) fn denied_root(config: &GitConfig) -> Option<(PathBuf, std::io::Error)> {
    git_roots(config, default_git_root())
        .ok()?
        .into_iter()
        .find_map(|root| {
            let error = fs::read_dir(&root).err()?;
            (error.kind() == std::io::ErrorKind::PermissionDenied).then_some((root, error))
        })
}

/// Calls `visit` with each repository the connection would read, until it breaks.
pub(crate) fn visit_git_repos(
    config: &GitConfig,
    visit: &mut impl FnMut(PathBuf) -> ControlFlow<()>,
) -> Result<()> {
    let home = default_git_root();
    for root in git_roots(config, home.clone())? {
        if visit_git_dir_input(&root, home.as_deref(), &AtomicBool::new(false), visit).is_break() {
            break;
        }
    }
    Ok(())
}

/// Visits `path` or the repositories under it; a set `cancelled` ends the walk like a break.
fn visit_git_dir_input(
    path: &Path,
    home: Option<&Path>,
    cancelled: &AtomicBool,
    visit: &mut impl FnMut(PathBuf) -> ControlFlow<()>,
) -> ControlFlow<()> {
    if path.join(".git").exists() {
        return visit(path.to_path_buf());
    }
    visit_repos(path, 0, 4, home, cancelled, visit)
}

fn visit_repos(
    root: &Path,
    depth: usize,
    max_depth: usize,
    home: Option<&Path>,
    cancelled: &AtomicBool,
    visit: &mut impl FnMut(PathBuf) -> ControlFlow<()>,
) -> ControlFlow<()> {
    if depth >= max_depth {
        return ControlFlow::Continue(());
    }
    let Ok(entries) = fs::read_dir(root) else {
        return ControlFlow::Continue(());
    };

    for entry in entries.flatten() {
        if cancelled.load(Ordering::Relaxed) {
            return ControlFlow::Break(());
        }
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_dir() {
            continue;
        }

        if path.join(".git").exists() {
            visit(path)?;
        } else if !is_skipped_dir(&path, home) {
            visit_repos(&path, depth + 1, max_depth, home, cancelled, visit)?;
        }
    }
    ControlFlow::Continue(())
}

fn is_skipped_dir(path: &Path, home: Option<&Path>) -> bool {
    let named = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| SKIPPED_DIR_NAMES.contains(&name));
    let in_home = home
        .and_then(|home| path.strip_prefix(home).ok())
        .is_some_and(|inside| SKIPPED_HOME_DIRS.iter().any(|dir| inside == Path::new(dir)));
    named || in_home
}
