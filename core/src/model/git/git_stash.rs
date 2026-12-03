use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A stash still on the repository's stack (`git stash list`), dated when it was made. Git keeps
/// no record of applying, popping or dropping one, so a stash shows only while it exists.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GitStash {
    /// The stash's subject as `git stash list` shows it (`On main: wip`, `WIP on main: …`),
    /// verbatim: text for people, never read for its parts. Absent when git recorded none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub message: Option<String>,
    /// The commit it was made on: the stash commit's first parent.
    pub base: String,
}
