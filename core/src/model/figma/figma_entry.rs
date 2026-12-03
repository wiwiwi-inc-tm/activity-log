use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{FigmaActivity, FigmaEditor};
use crate::model::{ConnectionName, FigmaTag, Timestamp};

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct FigmaEntry {
    #[ts(type = "\"figma\"")]
    pub source: FigmaTag,
    #[ts(as = "String")]
    pub connection: ConnectionName,
    pub id: String,
    #[ts(as = "String")]
    pub timestamp: Timestamp,
    pub file_key: String,
    pub file_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub editor: Option<FigmaEditor>,
    /// The Figma project (folder) the file was in when collected.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project: Option<String>,
    // The file or its comment's frame, when Figma supplied a node id.
    pub file_url: String,
    #[serde(flatten)]
    #[ts(flatten)]
    pub activity: FigmaActivity,
}

impl FigmaEntry {
    /// An entry with only what every Figma entry has; `editor` and the other optional fields
    /// are absent until set.
    pub fn new(
        id: impl Into<String>,
        timestamp: Timestamp,
        file_key: impl Into<String>,
        file_name: impl Into<String>,
        file_url: impl Into<String>,
        activity: FigmaActivity,
    ) -> Self {
        Self {
            source: FigmaTag,
            connection: ConnectionName::unstamped(),
            id: id.into(),
            timestamp,
            file_key: file_key.into(),
            file_name: file_name.into(),
            editor: None,
            project: None,
            file_url: file_url.into(),
            activity,
        }
    }
}
