use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Desktop requests that need a different presentation from ranked title matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub enum FindIntent {
    Overview,
    Person,
    Greeting,
}
