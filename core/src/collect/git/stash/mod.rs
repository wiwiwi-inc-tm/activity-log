use std::{
    collections::HashSet,
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Result, bail};
use gix::Repository;

use super::{bstr_to_string, gix_time_to_rfc3339};
use crate::{
    model::{CollectOptions, GitEntry, GitStash, Timestamp},
    platform::blocking::Stopped,
};

#[cfg(test)]
mod tests;

/// The stash stack: its top is this ref, the stashes below it are its reflog's lines.
pub(super) const STASH_REF: &str = "refs/stash";

/// The stashes on the stack (`git stash list`) made in the range, by every author: one entry
/// per stash commit, dated by its author time, the moment it was stashed. Only stashes still
/// there can be read; git keeps no record of one applied, popped or dropped.
pub(super) fn collect_stashes(
    repo: &Repository,
    repo_name: &str,
    options: &CollectOptions,
    cancelled: &AtomicBool,
) -> Result<Vec<GitEntry>> {
    let Some(reference) = repo.try_find_reference(STASH_REF)? else {
        return Ok(Vec::new());
    };
    // The stack is the reflog's lines (`git stash list`), oldest first: read forward, whatever
    // a line's length. Without a reflog there is no stash on it.
    let mut stack = Vec::new();
    let mut log = reference.log_iter();
    if let Some(lines) = log.all()? {
        for line in lines {
            let line = line?;
            stack.push((line.new_oid(), bstr_to_string(line.message)));
        }
    }

    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for (id, message) in stack.into_iter().rev() {
        if cancelled.load(Ordering::Relaxed) {
            bail!(Stopped);
        }
        // `git stash store` can put one stash on the stack twice.
        if !seen.insert(id) {
            continue;
        }
        let commit = repo.find_commit(id)?;
        let author = commit.author()?;
        let timestamp = Timestamp::parse(gix_time_to_rfc3339(author.time()?)?)?;
        if !options.contains(timestamp.utc()) {
            continue;
        }
        let Some(base) = commit.parent_ids().next() else {
            bail!("{id} is on the stash but is no stash: it has no parent");
        };
        entries.push(GitEntry::stash(
            repo_name.to_string(),
            id.to_string(),
            bstr_to_string(author.email),
            GitStash {
                message: (!message.is_empty()).then_some(message),
                base: base.to_string(),
            },
            timestamp,
        ));
    }
    Ok(entries)
}
