use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Why a successful collection may have omitted activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub enum IncompleteReason {
    /// An incomplete answer that may improve on a later request.
    PartialResponse,
    AccessRestricted,
    SourceLimit,
    /// A malformed row that another request is unlikely to repair.
    Unreadable,
}

impl IncompleteReason {
    pub fn is_temporary(self) -> bool {
        matches!(self, Self::PartialResponse)
    }
}
