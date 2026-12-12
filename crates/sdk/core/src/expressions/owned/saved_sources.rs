//! The message sources an owned GIF was saved from, kept in its durable record, so a message's
//! GIF can say whether this account already keeps it as a favorite. Acquisition records them;
//! the record's other fields, its references and the bytes stay in `persistence`.

use super::{Origin, OwnedGif, OwnedGifError, OwnedGifSource, persistence};
use crate::{ExpressionService, OutgoingError, Uuid};
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};

/// How many sources one owned GIF remembers, the most recent kept.
const MAX_SAVED_SOURCES: usize = 16;

/// A source as the record keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum SavedSource {
    Attachment(Uuid),
    EmbedImage { embed: Uuid, revision: String },
}

impl From<&OwnedGifSource> for SavedSource {
    fn from(source: &OwnedGifSource) -> Self {
        match source {
            OwnedGifSource::Attachment(id) => Self::Attachment(*id),
            OwnedGifSource::EmbedImage { embed, revision } => Self::EmbedImage {
                embed: *embed,
                revision: revision.clone(),
            },
        }
    }
}

impl Origin {
    /// Adds `source` as the most recent one this GIF was saved from.
    pub(super) fn remember(&mut self, source: SavedSource) {
        self.sources.retain(|held| *held != source);
        self.sources.push(source);
        let excess = self.sources.len().saturating_sub(MAX_SAVED_SOURCES);
        self.sources.drain(..excess);
    }
}

/// Writes `origin`'s sources into its existing record.
pub(super) fn record(tx: &Transaction<'_>, origin: &Origin) -> Result<(), OutgoingError> {
    tx.execute(
        "UPDATE expression_media SET payload=?4 WHERE server_id=?1 AND user_id=?2 AND id=?3",
        params![
            origin.account.server().as_bytes(),
            origin.account.user().as_bytes(),
            origin.gif.id.as_bytes(),
            serde_json::to_vec(origin).map_err(|_| OutgoingError::InvalidData)?
        ],
    )?;
    Ok(())
}

impl ExpressionService {
    /// The owned GIF this account keeps as a favorite that was saved from `source`, if any:
    /// what a message's GIF shows as already saved. A GIF taken out of the favorites, or saved
    /// by another account, is not found.
    /// # Errors
    /// Returns invalid input, a closed account or a durable read failure.
    pub async fn saved_owned_gif(
        &self,
        source: OwnedGifSource,
    ) -> Result<Option<OwnedGif>, OwnedGifError> {
        source.clone().media()?;
        let wanted = SavedSource::from(&source);
        let account = self.session.account();
        let registry = self.session.client.inner.registry.clone();
        super::run(&self.session, async move {
            let rows: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> = registry
                .readers
                .query(registry.path.clone(), move |tx| {
                    tx.prepare(
                        "SELECT m.id,m.digest,m.payload FROM expression_media m
                         WHERE m.server_id=?1 AND m.user_id=?2 AND EXISTS(
                             SELECT 1 FROM expression_media_refs r
                             WHERE r.server_id=m.server_id AND r.user_id=m.user_id
                             AND r.gif_id=m.id AND r.kind='favorite')",
                    )?
                    .query_map(
                        params![account.server().as_bytes(), account.user().as_bytes()],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )?
                    .collect()
                })
                .await?;
            for (id, digest, payload) in rows {
                let id = Uuid::from_slice(&id).map_err(|_| OutgoingError::InvalidData)?;
                let origin = persistence::decode(account, id, &digest, &payload)?;
                if origin.sources.contains(&wanted) {
                    return Ok(Some(origin.gif));
                }
            }
            Ok(None)
        })
        .await
    }
}
