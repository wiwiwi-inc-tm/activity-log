mod discovery;
mod history;
mod identity;
mod stash;
#[cfg(test)]
mod tests;
#[cfg(any(target_os = "windows", test))]
mod windows;

use std::{
    collections::HashSet,
    fs,
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Result, anyhow};
use chrono::{DateTime, FixedOffset};
use gix::bstr::{BStr, ByteSlice};

use crate::{
    diagnostics,
    model::{CollectOptions, GitEntry, IncompleteReason, Omissions},
    platform::blocking::{Stopped, blocking_until_dropped},
    provider::{connection::ConnectionLocation, git::GitConfig},
};

pub(crate) use discovery::{denied_root, open_repo_strict, visit_git_repos};
use discovery::{repo_label, resolve_git_repos};
#[cfg(test)]
pub(crate) use discovery::{resolve_git_repos_from_roots, resolve_git_repos_with_home_root};
use history::collect_repo_entries;
#[cfg(target_os = "windows")]
use history::history_cutoff;
#[cfg(any(target_os = "windows", test))]
use history::{UnreadableStashBase, warn_unreadable_refs};
pub use identity::GitCollection;
use identity::{git_cli_user_email, repo_user_email};
pub(crate) use identity::{keep_own, report_identities};
use stash::collect_stashes;

#[cfg(not(target_os = "windows"))]
use self::fallback as imp;
#[cfg(target_os = "windows")]
use self::windows as imp;

/// Whether a WSL distribution has a repository under the target's folders, for the provider's
/// check.
#[cfg(target_os = "windows")]
pub(crate) use self::windows::has_wsl_repos;

#[cfg(not(target_os = "windows"))]
mod fallback {
    use anyhow::{Result, bail};

    use super::{RepoCommits, WslTarget};
    use crate::model::CollectOptions;

    pub(super) fn collect_wsl(
        target: &WslTarget,
        _options: &CollectOptions,
        _cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<RepoCommits> {
        bail!("WSL {} needs Windows", target.distro)
    }
}

/// What to read from one WSL distribution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WslTarget {
    pub distro: String,
    /// Repositories, or folders searched for them; `~` is the distribution's home.
    pub dirs: Vec<String>,
}

/// Everything read from the repositories, before keeping the user's own commits.
#[derive(Debug, Default)]
pub(crate) struct RepoCommits {
    pub repos: Vec<RepoHistory>,
    pub omissions: Omissions,
    /// Emails configured outside any repository, such as a WSL distribution's global config.
    pub identities: Vec<String>,
}

/// One repository's commits and live stashes in the range, by every author.
#[derive(Debug)]
pub(crate) struct RepoHistory {
    /// The name used in messages, such as `api` or `NixOS:api`.
    pub label: String,
    /// The repository's effective `user.email`.
    pub email: Option<String>,
    pub entries: Vec<GitEntry>,
}

/// Reads the repositories of one Git connection, with commits by every author; the provider
/// keeps the user's own once all connections are read.
pub(crate) async fn collect_git(
    options: &CollectOptions,
    config: &GitConfig,
    location: ConnectionLocation,
) -> Result<RepoCommits> {
    let options = *options;
    let config = config.clone();
    blocking_until_dropped("Git collection", move |cancelled| match location {
        ConnectionLocation::Local => collect_local_repos(&options, &config, cancelled),
        // Commits only: a WSL distribution's stashes are not read yet.
        ConnectionLocation::Wsl(distro) => {
            let target = WslTarget {
                distro,
                dirs: config.wsl_dirs()?,
            };
            imp::collect_wsl(&target, &options, cancelled)
        }
    })
    .await?
}

/// The basic implementation: repositories on this machine's file system, read with gix. Stops
/// between repositories and commits once `cancelled` is set.
pub(crate) fn collect_local_repos(
    options: &CollectOptions,
    config: &GitConfig,
    cancelled: &AtomicBool,
) -> Result<RepoCommits> {
    let stopped = || anyhow::Error::new(Stopped);
    let dirs = resolve_git_repos(config, cancelled)?;
    if cancelled.load(Ordering::Relaxed) {
        return Err(stopped());
    }
    let mut repos = Vec::new();
    let mut omissions = Omissions::default();
    let mut via_cli = 0;
    let mut seen = HashSet::new();
    let mut worktrees = 0;
    diagnostics::info("git", format!("Scanning {} repositories", dirs.len()));

    for repo_path in dirs {
        if cancelled.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        let repo = match open_repo_strict(&repo_path) {
            Ok(repo) => repo,
            Err(err) => {
                omissions.record(options, IncompleteReason::Unreadable);
                diagnostics::warn(
                    "git",
                    format!("Skipped {}: cannot open: {err}", repo_path.display()),
                );
                continue;
            }
        };
        // Worktrees of one repository share its history; it is read once, under its own name.
        let common_dir = repo.common_dir();
        let common_dir = fs::canonicalize(common_dir).unwrap_or_else(|_| common_dir.to_path_buf());
        if !seen.insert(common_dir.clone()) {
            worktrees += 1;
            continue;
        }
        let repo_name = repo_label(&common_dir);
        let email = repo_user_email(&repo).or_else(|| {
            let email = git_cli_user_email(&repo_path)?;
            via_cli += 1;
            Some(email)
        });
        let mut entries =
            match collect_repo_entries(&repo, &repo_name, options, cancelled, &mut omissions) {
                Ok(commits) => commits,
                Err(_) if cancelled.load(Ordering::Relaxed) => return Err(stopped()),
                Err(err) => {
                    omissions.record(options, IncompleteReason::Unreadable);
                    diagnostics::warn(
                        "git",
                        format!(
                            "Skipped {}: reading history failed: {err}",
                            repo_path.display()
                        ),
                    );
                    Vec::new()
                }
            };
        // Apart from the history: stashes that cannot be read never cost its commits.
        match collect_stashes(&repo, &repo_name, options, cancelled) {
            Ok(stashes) => entries.extend(stashes),
            Err(_) if cancelled.load(Ordering::Relaxed) => return Err(stopped()),
            Err(err) => {
                omissions.record(options, IncompleteReason::Unreadable);
                diagnostics::warn(
                    "git",
                    format!(
                        "Skipped the stashes of {}: reading them failed: {err}",
                        repo_path.display()
                    ),
                );
            }
        }
        repos.push(RepoHistory {
            label: repo_name,
            email,
            entries,
        });
    }

    if via_cli > 0 {
        diagnostics::info(
            "git",
            format!("Read user.email from the git command for {via_cli} repositories"),
        );
    }
    if worktrees > 0 {
        diagnostics::info(
            "git",
            format!("Read {worktrees} more worktrees through their main repository"),
        );
    }
    Ok(RepoCommits {
        repos,
        omissions,
        identities: Vec::new(),
    })
}

fn gix_time_to_rfc3339(time: gix::date::Time) -> Result<String> {
    let datetime = DateTime::from_timestamp(time.seconds, 0)
        .ok_or_else(|| anyhow!("invalid git timestamp: {}", time.seconds))?;
    let offset = FixedOffset::east_opt(time.offset)
        .ok_or_else(|| anyhow!("invalid git timestamp offset: {}", time.offset))?;
    Ok(datetime.with_timezone(&offset).to_rfc3339())
}

fn bstr_to_string(input: &BStr) -> String {
    input.to_str_lossy().into_owned()
}
