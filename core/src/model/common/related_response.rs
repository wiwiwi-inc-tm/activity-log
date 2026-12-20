use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::find_intent::FindIntent;

/// An intent or positions in the visible titles. Neither echoes the input.
#[derive(Debug, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(deny_unknown_fields, untagged)]
#[ts(export, untagged)]
pub enum RelatedResponse {
    Matches { indices: Vec<usize> },
    Intent { intent: FindIntent },
}

impl RelatedResponse {
    /// Direct and related hits share these slots.
    pub const MAX_RESULTS: usize = 5;
}
