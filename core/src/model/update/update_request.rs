use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The offered version a download or an install is meant for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct UpdateRequest {
    pub version: String,
}
