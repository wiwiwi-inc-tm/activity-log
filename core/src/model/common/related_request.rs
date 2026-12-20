use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Visible titles in Timeline order for one offline desktop search.
#[derive(Deserialize, Serialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RelatedRequest {
    pub query: String,
    pub titles: Vec<String>,
}

impl RelatedRequest {
    pub const MAX_TITLES: usize = 256;
    /// Applies to the query and each title separately.
    pub const MAX_TEXT_BYTES: usize = 512;
}
