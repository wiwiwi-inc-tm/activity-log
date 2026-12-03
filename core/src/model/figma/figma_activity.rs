use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::FigmaRunStart;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(
    export,
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FigmaActivity {
    VersionSaved {
        version_id: String,
        label: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        description: Option<String>,
    },
    Edited {
        version_id: String,
        /// Where its run of autosaves starts; absent where the versions read did not reach back
        /// to a named version or the file's start, and then it joins no run.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        run_start: Option<FigmaRunStart>,
    },
    Commented {
        comment_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        message: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        node_id: Option<String>,
        resolved: bool,
        /// The number Figma shows beside the thread.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        number: Option<u32>,
    },
    Replied {
        comment_id: String,
        parent_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        message: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        node_id: Option<String>,
        /// The number of the thread replied in: its root comment's.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        thread_number: Option<u32>,
    },
}

/// Each kind with what it always carries. Fields added later start absent, so callers outside
/// the collector need not name them.
impl FigmaActivity {
    pub fn version_saved(
        version_id: impl Into<String>,
        label: impl Into<String>,
        description: Option<String>,
    ) -> Self {
        Self::VersionSaved {
            version_id: version_id.into(),
            label: label.into(),
            description,
        }
    }

    pub fn edited(version_id: impl Into<String>) -> Self {
        Self::Edited {
            version_id: version_id.into(),
            run_start: None,
        }
    }

    pub fn commented(
        comment_id: impl Into<String>,
        message: Option<String>,
        node_id: Option<String>,
        resolved: bool,
    ) -> Self {
        Self::Commented {
            comment_id: comment_id.into(),
            message,
            node_id,
            resolved,
            number: None,
        }
    }

    pub fn replied(
        comment_id: impl Into<String>,
        parent_id: impl Into<String>,
        message: Option<String>,
        node_id: Option<String>,
    ) -> Self {
        Self::Replied {
            comment_id: comment_id.into(),
            parent_id: parent_id.into(),
            message,
            node_id,
            thread_number: None,
        }
    }
}
