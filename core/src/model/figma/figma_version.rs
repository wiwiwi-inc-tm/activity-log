use serde::Deserialize;

use super::{figma_user::FigmaUser, figma_version_id::FigmaVersionId};
use crate::model::Timestamp;

#[derive(Debug, Deserialize)]
pub(crate) struct FigmaVersion {
    pub(crate) id: FigmaVersionId,
    pub(crate) created_at: Timestamp,
    pub(crate) user: FigmaUser,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) label: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) description: Option<String>,
}
