use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{git_commit::GitCommit, git_stash::GitStash};

/// What a Git entry records: a commit, or a stash that is still on the stack.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export, tag = "type", rename_all = "camelCase")]
pub enum GitActivity {
    Committed(GitCommit),
    Stashed(GitStash),
}
