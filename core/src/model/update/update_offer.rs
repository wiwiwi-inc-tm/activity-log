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
    // The release's changelog as plain text (unsigned); absent when it has none, never blank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub notes: Option<String>,
}
