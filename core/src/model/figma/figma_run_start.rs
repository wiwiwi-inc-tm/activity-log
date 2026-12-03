use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Where an autosave's run of autosaves starts: after the newest named version saved before it,
/// by anyone, or at the file's first version. Versions saved later do not change it, so a cached
/// day stays right as the file goes on. Editing old history (naming or deleting an older
/// checkpoint) does change it: a day cached before such an edit shows the old runs until the day
/// is fetched again (7 days for a settled day).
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
