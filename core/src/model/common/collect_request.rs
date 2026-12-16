use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::collect_mode::CollectMode;

/// Instants as RFC 3339 strings; `start` is inclusive, `end` exclusive.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CollectRequest {
    pub start: String,
    pub end: String,
    #[serde(default, skip_serializing_if = "CollectMode::is_normal")]
    #[ts(as = "Option<CollectMode>", optional)]
    pub mode: CollectMode,
}
