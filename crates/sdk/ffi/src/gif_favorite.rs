//! Favorite metadata is derived from original message embeds by the shared provider rules.

use papo_sdk_ui as ui;

use crate::{error::FfiError, expressions::FfiGif, identity::parse_uuid, message::FfiMessage};

#[uniffi::export]
impl FfiMessage {
    /// Derives the first supported favorite from this original message's admitted embeds.
    ///
    /// The shared helper owns provider identity, normalized media addresses and bounded titles.
    /// This neither downloads media nor changes the account's favorites.
    #[must_use]
    pub fn favorite_gif(&self) -> Option<FfiGif> {
        ui::favorite_gif(&self.inner).as_ref().map(Into::into)
    }

    /// Derives favorite metadata for one original embed, for a preview's individual star action.
    /// # Errors
    /// Returns malformed identity or `NotFound` when the embed is absent from this message revision.
    /// A present embed outside the shared supported-provider policy returns none.
    pub fn favorite_gif_for_embed(&self, embed_id: &str) -> Result<Option<FfiGif>, FfiError> {
        let embed_id = parse_uuid(embed_id)?;
        let embed = self
            .inner
            .embeds
            .iter()
            .flatten()
            .find(|embed| embed.id.as_deref().and_then(|id| id.parse().ok()) == Some(embed_id))
            .ok_or(FfiError::NotFound)?;
        Ok(ui::favorite_gif_of(embed).as_ref().map(Into::into))
    }
}
