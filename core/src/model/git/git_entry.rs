use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

use super::{git_activity::GitActivity, git_commit::GitCommit, git_stash::GitStash};
use crate::model::{ConnectionName, GitTag, Timestamp};

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GitEntry {
    #[ts(type = "\"git\"")]
    pub source: GitTag,
    /// The connection within its kind, such as `oss`; stamped by the runtime before the entry is
    /// cached or sent.
    #[ts(as = "String")]
    pub connection: ConnectionName,
    /// The source's own id for the entry (a commit hash, an event id), unique within its
    /// connection: `source`, `connection` and `id` identify an entry.
    pub id: String,
    #[ts(as = "String")]
    pub timestamp: Timestamp,
    pub repo: String,
    /// The author's email: the commit's, or the stash commit's. The user's own work is told
    /// apart by it.
    pub author: String,
    /// Always written; read as `committed` when absent, as entries before stashes were sent
    /// (an export request from an older dashboard).
    #[serde(flatten, deserialize_with = "read_activity")]
    #[ts(flatten)]
    pub activity: GitActivity,
}

impl GitEntry {
    /// A commit's entry, named by its hash.
    pub fn new(
        repo: String,
        hash: String,
        message: String,
        author: String,
        branch: Option<String>,
        timestamp: Timestamp,
    ) -> Self {
        Self {
            source: GitTag,
            connection: ConnectionName::unstamped(),
            id: hash.clone(),
            timestamp,
            repo,
            author,
            activity: GitActivity::Committed(GitCommit {
                hash,
                message,
                branch,
                gitlab_event: None,
                github_event: None,
            }),
        }
    }

    /// A live stash's entry, named by its stash commit.
    pub fn stash(
        repo: String,
        stash_commit: String,
        author: String,
        stash: GitStash,
        timestamp: Timestamp,
    ) -> Self {
        Self {
            source: GitTag,
            connection: ConnectionName::unstamped(),
            id: stash_commit,
            timestamp,
            repo,
            author,
            activity: GitActivity::Stashed(stash),
        }
    }

    /// The commit, unless the entry is a stash.
    pub fn commit(&self) -> Option<&GitCommit> {
        match &self.activity {
            GitActivity::Committed(commit) => Some(commit),
            GitActivity::Stashed(_) => None,
        }
    }

    pub(crate) fn commit_mut(&mut self) -> Option<&mut GitCommit> {
        match &mut self.activity {
            GitActivity::Committed(commit) => Some(commit),
            GitActivity::Stashed(_) => None,
        }
    }

    pub(crate) fn has_host_event(&self) -> bool {
        self.commit().is_some_and(GitCommit::has_host_event)
    }
}

/// Reads the activity by its `type`, a commit where there is none.
fn read_activity<'de, D>(deserializer: D) -> Result<GitActivity, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error as _;

    let mut fields = Map::deserialize(deserializer)?;
    fields
        .entry("type")
        .or_insert_with(|| Value::from("committed"));
    GitActivity::deserialize(Value::Object(fields)).map_err(D::Error::custom)
}
