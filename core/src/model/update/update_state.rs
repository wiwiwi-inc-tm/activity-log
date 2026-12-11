use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::model::Timestamp;

use super::{UpdateFailure, UpdateOffer, UpdatesOff};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(
    export,
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UpdateState {
    Off {
        reason: UpdatesOff,
    },
    Checking {
        offer: Option<UpdateOffer>,
    },
    UpToDate {
        #[ts(as = "String")]
        checked_at: Timestamp,
    },
    Available {
        offer: UpdateOffer,
        #[ts(as = "String")]
        checked_at: Timestamp,
    },
    CheckFailed {
        failure: UpdateFailure,
        offer: Option<UpdateOffer>,
        #[ts(as = "String")]
        at: Timestamp,
    },
    Confirming {
        offer: UpdateOffer,
    },
    Downloading {
        offer: UpdateOffer,
        #[ts(type = "number")]
        received_bytes: u64,
        #[ts(type = "number | null")]
        total_bytes: Option<u64>,
    },
    Installing {
        offer: UpdateOffer,
    },
    InstallFailed {
        failure: UpdateFailure,
        offer: UpdateOffer,
    },
}
