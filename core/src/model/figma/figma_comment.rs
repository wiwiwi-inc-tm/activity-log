use serde::{Deserialize, Deserializer, de::Error};
use serde_json::Value;

use super::{figma_comment_position::FigmaCommentPosition, figma_user::FigmaUser};
use crate::model::Timestamp;

#[derive(Debug, Deserialize)]
pub(crate) struct FigmaComment {
    pub(crate) id: String,
    pub(crate) user: FigmaUser,
    pub(crate) created_at: Timestamp,
    pub(crate) parent_id: Option<String>,
    pub(crate) message: String,
    pub(crate) resolved_at: Option<Timestamp>,
    pub(crate) client_meta: Option<FigmaCommentPosition>,
    /// The thread's number, on top-level comments only.
    #[serde(default, deserialize_with = "thread_number")]
    pub(crate) order_id: Option<u32>,
}

impl FigmaComment {
    pub(crate) fn node_id(&self) -> Option<&str> {
        self.client_meta.as_ref()?.node_id.as_deref()
    }
}

/// Absent, `null` or empty text is no number (Figma writes an empty text for "none", as it does
/// for `parent_id`); a number or its digits as text is one. Any other value is refused, so a
/// changed answer fails the read instead of losing the number unnoticed.
fn thread_number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    let number = match Value::deserialize(deserializer)? {
        Value::Null => return Ok(None),
        Value::String(text) if text.is_empty() => return Ok(None),
        Value::Number(number) => number.as_u64().and_then(|n| u32::try_from(n).ok()),
        Value::String(text) if text.bytes().all(|byte| byte.is_ascii_digit()) => {
            text.parse::<u32>().ok()
        }
        _ => None,
    };
    number
        .map(Some)
        .ok_or_else(|| D::Error::custom("expected a Figma comment number"))
}
