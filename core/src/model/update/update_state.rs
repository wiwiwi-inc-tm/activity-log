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
    /// `checked_at` is `None` until a check has finished.
    Idle {
        #[ts(as = "Option<String>")]
        checked_at: Option<Timestamp>,
    },
    /// `offer` is the one found before, still shown during a re-check.
    Checking {
        offer: Option<UpdateOffer>,
    },
    Available {
        offer: UpdateOffer,
    },
    Downloading {
        offer: UpdateOffer,
        #[ts(type = "number")]
        received_bytes: u64,
        #[ts(type = "number | null")]
        total_bytes: Option<u64>,
    },
    /// Downloaded and verified, waiting for the user to install it.
    Ready {
        offer: UpdateOffer,
    },
    Installing {
        offer: UpdateOffer,
    },
    Failed {
        failure: UpdateFailure,
        offer: Option<UpdateOffer>,
    },
}
