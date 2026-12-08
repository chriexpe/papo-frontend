//! Typed reaction identity, shared by affordances, picker ranking and durable operation inputs.
use crate::{error::FfiError, identity::parse_uuid};
use papo_sdk_ui::operations::ReactionEmoji;
/// Exact reaction identity; display names never substitute for a backend UUID or glyph.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiReactionEmoji {
    /// A server custom emoji.
    Custom {
        /// Exact backend emoji UUID.
        emoji_id: String,
    },
    /// A Unicode emoji sequence.
    Unicode {
        /// Complete original glyph sequence, including variation selectors.
        glyph: String,
    },
}
impl From<&ReactionEmoji> for FfiReactionEmoji {
    fn from(value: &ReactionEmoji) -> Self {
        match value {
            ReactionEmoji::Custom(id) => Self::Custom {
                emoji_id: id.to_string(),
            },
            ReactionEmoji::Unicode(glyph) => Self::Unicode {
                glyph: glyph.clone(),
            },
        }
    }
}
impl From<ReactionEmoji> for FfiReactionEmoji {
    fn from(value: ReactionEmoji) -> Self {
        (&value).into()
    }
}
impl TryFrom<FfiReactionEmoji> for ReactionEmoji {
    type Error = FfiError;
    fn try_from(value: FfiReactionEmoji) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiReactionEmoji::Custom { emoji_id } => Self::Custom(parse_uuid(&emoji_id)?),
            FfiReactionEmoji::Unicode { glyph } => Self::Unicode(glyph),
        })
    }
}
