use serde::{Deserialize, Deserializer, Serialize};
use strum::EnumString;
use ts_rs::TS;

/// Freshness policy for one collection.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, EnumString, TS)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
#[ts(export, rename_all = "lowercase")]
pub enum CollectMode {
    #[default]
    Normal,
    Force,
}

impl CollectMode {
    pub(super) fn is_normal(&self) -> bool {
        *self == Self::Normal
    }
}

// Serde's enum decoder also accepts {"force":null}. Only a string can opt in.
impl<'de> Deserialize<'de> for CollectMode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}
