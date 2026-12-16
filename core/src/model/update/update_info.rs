use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::UpdateState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct UpdateInfo {
    pub installed: String,
    #[ts(type = "number")]
    pub revision: u64,
    pub state: UpdateState,
}
