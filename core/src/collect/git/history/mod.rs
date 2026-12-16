use std::{
    collections::HashSet,
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use gix::{ObjectId, Repository, revision::walk::Sorting};

use super::{bstr_to_string, gix_time_to_rfc3339, stash::STASH_REF};
use crate::{
    diagnostics,
    model::{CollectOptions, GitEntry, IncompleteReason, Omissions, Timestamp},
    platform::blocking::Stopped,
};

#[cfg(test)]
mod tests;

/// Commits are kept by author time, but history can only be cut short by commit time, and a
/// commit can be recorded before it was authored or before its parent (a clock off, a rebase
/// or patches applied with their dates). So history is read from this long before the range:
/// such work is found within the margin, and a branch tip is always read with its parents,
/// however old its own date. Reading all of history would cost about 5 µs per commit of every
/// repository in each collection (2 s for 400,000 commits).
const HISTORY_MARGIN: chrono::Duration = chrono::Duration::days(30);

/// The commit time before which history is not read, for `options`.
pub(super) fn history_cutoff(options: &CollectOptions) -> DateTime<Utc> {
    options.start - HISTORY_MARGIN
}

/// Every commit in the range reachable from any ref, by any author.
pub(super) fn collect_repo_entries(
    repo: &Repository,
    repo_name: &str,
    options: &CollectOptions,
    cancelled: &AtomicBool,
    omissions: &mut Omissions,
) -> Result<Vec<GitEntry>> {
    let head = head_target(repo);
    let cutoff = history_cutoff(options).timestamp();
    let mut entries = Vec::new();
    let mut keep = |commit: gix::Commit<'_>| -> Result<()> {
        let decoded = commit.decode()?;
        let author_signature = commit.author()?;
        let author = bstr_to_string(author_signature.email);
        let timestamp = Timestamp::parse(gix_time_to_rfc3339(author_signature.time()?)?)?;
        if !options.contains(timestamp.utc()) {
            return Ok(());
        }
        let branch = head
            .as_ref()
            .filter(|(head_id, _)| *head_id == commit.id)
            .map(|(_, branch)| branch.clone());
        entries.push(GitEntry::new(
            repo_name.to_string(),
            commit.id.to_string(),
            bstr_to_string(decoded.message_summary().as_ref()),
            author,
            branch,
            timestamp,
        ));
        Ok(())
    };

    // The walk below leaves out every commit recorded before the cutoff, with what is behind
    // it; a tip that old is read here and the walk starts from its parents.
    let mut starts = Vec::new();
    let roots = walk_roots(repo)?;
    if let Some(first) = &roots.unreadable {
        omissions.record(options, IncompleteReason::Unreadable);
        warn_unreadable_refs(repo_name, roots.skipped, first);
    }
    for tip in roots.tips {
        let commit = repo.find_commit(tip)?;
        if commit.time()?.seconds >= cutoff {
            starts.push(tip);
        } else {
            starts.extend(commit.parent_ids().map(|id| id.detach()));
            keep(commit)?;
        }
    }

    let walk = repo
        .rev_walk(starts)
        .sorting(Sorting::ByCommitTimeCutoff {
            order: Default::default(),
            seconds: cutoff,
        })
        .all()?;
    for item in walk {
        if cancelled.load(Ordering::Relaxed) {
            bail!(Stopped);
        }
        keep(item?.id().object()?.into_commit())?;
    }

    Ok(entries)
}

fn head_target(repo: &Repository) -> Option<(ObjectId, String)> {
    let branch = repo
        .head_name()
        .ok()
        .flatten()
        .map(|name| name.shorten().to_string())?;
    let commit = repo.head_commit().ok()?;
    Some((commit.id, branch))
}

/// Whether `name` is the stash or a ref under it (`refs/stash/…`).
fn is_stash_ref(name: &gix::refs::FullNameRef) -> bool {
    let name = name.as_bstr();
    name == STASH_REF
        || name
            .strip_prefix(STASH_REF.as_bytes())
            .is_some_and(|rest| rest.starts_with(b"/"))
}

/// The one warning per repository for the references its history walk left out.
pub(super) fn warn_unreadable_refs(repo: &str, skipped: usize, first: &dyn std::fmt::Display) {
    diagnostics::warn(
        "git",
        format!("Skipped {skipped} references of {repo} that cannot be read, such as: {first:#}"),
    );
}

/// A stash whose base, the commit it was made on, the repository cannot read (a shallow or
/// partial clone may lack it), so it is no root of the history walk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UnreadableStashBase {
    pub stash: String,
    pub base: String,
}

impl std::fmt::Display for UnreadableStashBase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the commit {} the stash {} was made on cannot be read",
            self.base, self.stash
        )
    }
}

/// How many symbolic refs a name is followed through, as git does.
const SYMREF_HOPS: usize = 5;

/// Whether `reference` is the stash, a ref under it, or a symbolic ref that leads to one
/// (`refs/remotes/origin/stash` → `refs/stash`), told by names, before any object is read.
fn names_a_stash(reference: &gix::Reference<'_>) -> Result<bool> {
    let mut current = reference.clone();
    for _ in 0..=SYMREF_HOPS {
        if is_stash_ref(current.name()) {
            return Ok(true);
        }
        match current.target() {
            gix::refs::TargetRef::Object(_) => return Ok(false),
            gix::refs::TargetRef::Symbolic(name) if is_stash_ref(name) => return Ok(true),
            gix::refs::TargetRef::Symbolic(_) => {}
        }
        current = match current.follow() {
            Some(next) => next?,
            None => return Ok(false),
        };
    }
    bail!(
        "{} leads through more than {SYMREF_HOPS} symbolic refs",
        reference.name().as_bstr()
    )
}

/// Where the commit walk starts.
struct WalkRoots {
    tips: Vec<ObjectId>,
    /// References that could not be read or peeled, left out of the walk.
    skipped: usize,
    /// Why the first of them could not be.
    unreadable: Option<anyhow::Error>,
}

/// The commit each ref names, but for a stash's ref (or one that leads to it) the commit the stash
/// was made on: a stash's own commits (its work in progress, index and untracked files) are no
/// history, while what it was made on is, even once no branch holds it. A reference that cannot
/// be read or peeled, or a stash whose base cannot be read (a shallow or partial clone), is
/// skipped, so it costs none of the others.
fn walk_roots(repo: &Repository) -> Result<WalkRoots> {
    let references = repo.references()?;
    let mut roots = WalkRoots {
        tips: Vec::new(),
        skipped: 0,
        unreadable: None,
    };
    let mut seen = HashSet::new();

    for reference in references.all()? {
        let tip = reference
            .map_err(anyhow::Error::from)
            .and_then(|mut reference| {
                let stash = names_a_stash(&reference)?;
                let id = reference.peel_to_id()?.detach();
                Ok((stash, id))
            });
        let (stash, id) = match tip {
            Ok(tip) => tip,
            Err(err) => {
                roots.skipped += 1;
                roots.unreadable.get_or_insert(err);
                continue;
            }
        };
        let object = match repo.find_object(id) {
            Ok(object) => object,
            Err(error) => {
                roots.skipped += 1;
                roots.unreadable.get_or_insert(error.into());
                continue;
            }
        };
        // A ref of a tag or a tree names no history.
        let Ok(commit) = object.try_into_commit() else {
            continue;
        };
        let root = if stash {
            let Some(base) = commit.parent_ids().next() else {
                continue;
            };
            let base = base.detach();
            if let Err(err) = repo.find_commit(base) {
                roots.skipped += 1;
                roots
                    .unreadable
                    .get_or_insert(anyhow::Error::new(err).context(UnreadableStashBase {
                        stash: id.to_string(),
                        base: base.to_string(),
                    }));
                continue;
            }
            base
        } else {
            id
        };
        if seen.insert(root) {
            roots.tips.push(root);
        }
    }

    Ok(roots)
}
