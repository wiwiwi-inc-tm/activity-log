use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::UpdateDelivery;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct UpdateOffer {
    pub version: String,
    pub release_page: String,
    pub delivery: UpdateDelivery,
}
