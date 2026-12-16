use std::{collections::BTreeSet, path::Path, sync::Mutex};

use gix::Repository;

use super::{RepoCommits, bstr_to_string};
use crate::{diagnostics, model::GitEntry, platform::parsed_output_command};

#[cfg(test)]
mod tests;

pub(super) fn repo_user_email(repo: &Repository) -> Option<String> {
    let value = repo.config_snapshot().string("user.email")?;
    let email = bstr_to_string(value.as_ref()).trim().to_string();
    (!email.is_empty()).then_some(email)
}

/// Asks the git command when the config files gix reads have no user.email. Git for Windows
/// can find a global config gix does not, for example under `HOMEDRIVE`/`HOMEPATH` on a network
/// home or in the installation's system config.
pub(super) fn git_cli_user_email(repo_path: &Path) -> Option<String> {
    let output = parsed_output_command("git")
        .arg("-C")
        .arg(repo_path)
        .args(["config", "--get", "user.email"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let email = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!email.is_empty()).then_some(email)
}

/// Emails found while collecting, across every Git connection, so a repository without
/// `user.email` is matched by the emails of the others, even in another location.
#[derive(Debug, Default)]
pub struct GitCollection {
    found: Mutex<FoundIdentities>,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct FoundIdentities {
    /// Lowercased: git hosts compare emails case-insensitively.
    pub identities: BTreeSet<String>,
    pub without_email: Vec<String>,
}

impl GitCollection {
    pub(crate) fn record(&self, commits: &RepoCommits) {
        let mut found = self
            .found
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        found.identities.extend(
            commits
                .repos
                .iter()
                .filter_map(|repo| repo.email.as_deref())
                .chain(commits.identities.iter().map(String::as_str))
                .map(normalize_email)
                .filter(|email| !email.is_empty()),
        );
        found.without_email.extend(
            commits
                .repos
                .iter()
                .filter(|repo| repo.email.is_none())
                .map(|repo| repo.label.clone()),
        );
    }

    pub(crate) fn found(&self) -> FoundIdentities {
        self.found
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

/// Keeps the commits and stashes authored with one of `identities`; returns them and how many
/// were not.
pub(crate) fn keep_own(
    identities: &BTreeSet<String>,
    entries: Vec<GitEntry>,
) -> (Vec<GitEntry>, usize) {
    let (own, other): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|entry| identities.contains(&normalize_email(&entry.author)));
    (own, other.len())
}

/// Logs how commits were matched across all Git connections.
pub(crate) fn report_identities(found: &FoundIdentities, ignored: usize) {
    if found.identities.is_empty() {
        if !found.without_email.is_empty() {
            diagnostics::warn(
                "git",
                format!(
                    "Skipped {} repositories: no user.email is set in any of them, so your commits cannot be told apart (set it with `git config --global user.email`): {}",
                    found.without_email.len(),
                    found.without_email.join(", ")
                ),
            );
        }
        return;
    }
    // Repositories without their own user.email are matched by these too.
    let ignored = if ignored > 0 {
        format!("; ignored {ignored} by other authors")
    } else {
        String::new()
    };
    let identities = found.identities.iter().cloned().collect::<Vec<_>>();
    diagnostics::info(
        "git",
        format!("Keeping commits by {}{ignored}", identities.join(", ")),
    );
}

/// One collection's own commits, as the provider gets them across connections.
#[cfg(test)]
pub(super) fn own_commits(commits: RepoCommits) -> (FoundIdentities, Vec<GitEntry>, usize) {
    let collection = GitCollection::default();
    collection.record(&commits);
    let found = collection.found();
    let all = commits
        .repos
        .into_iter()
        .flat_map(|repo| repo.entries)
        .collect();
    let (own, ignored) = keep_own(&found.identities, all);
    (found, own, ignored)
}
