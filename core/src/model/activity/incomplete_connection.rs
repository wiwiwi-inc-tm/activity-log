use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::model::{ConnectionId, IncompleteReason};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct IncompleteConnection {
    pub connection: ConnectionId,
    pub reasons: Vec<IncompleteReason>,
}
