use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Where an autosave's run of autosaves starts: after the newest named version saved before it,
/// by anyone, or at the file's first version. What came before an autosave never changes, so a
/// cached day keeps the same value as a fresh read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(
    export,
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FigmaRunStart {
    AfterVersion { version_id: String },
    FileStart,
}
