use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{InstallUpdateOutcome, UpdateInfo};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct InstallUpdateAnswer {
    #[ts(inline)]
    pub outcome: InstallUpdateOutcome,
    pub info: UpdateInfo,
}
