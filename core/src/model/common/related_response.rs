use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Positions in this request's titles, most similar first.
#[derive(Debug, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RelatedResponse {
    pub indices: Vec<usize>,
}

impl RelatedResponse {
    /// Direct and related hits share these slots.
    pub const MAX_RESULTS: usize = 5;
}
