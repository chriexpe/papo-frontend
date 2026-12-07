//! Pictures that arrive inside other answers. Every connection reads `GET /server`, whose answer
//! carries the server icon, and a profile read carries the person's avatar; that read stores the
//! picture under the same key any reader asks for, so no separate download asks again. An
//! answer that states there is no picture removes the held one; one whose picture is unusable,
//! or that leaves it out, keeps it.
//!
//! The same picture again writes nothing. Owns only what an answer means for its picture. Decoding is `discovery`'s and
//! `inline_avatar`'s; storing is the media index's.

use super::{MediaError, MediaSource, MediaStore, index::Reference};
use crate::Session;
use sha2::{Digest, Sha256};

/// What one answer says about its picture.
enum Stated {
    /// This picture.
    Picture(Vec<u8>),
    /// There is none: no bytes, and a blank format.
    None,
    /// Bytes that don't decode or are too large, or an answer that leaves the format out.
    Unusable,
}

/// Which of the three `bytes`, the answer's `blob` and its `format` say.
fn stated(bytes: Option<Vec<u8>>, blob: Option<&str>, format: Option<&str>) -> Stated {
    if let Some(bytes) = bytes.filter(|bytes| !bytes.is_empty()) {
        return Stated::Picture(bytes);
    }
    let no_bytes = blob.is_none_or(str::is_empty);
    let blank_format = format.is_some_and(|format| format.trim().is_empty());
    if no_bytes && blank_format {
        Stated::None
    } else {
        Stated::Unusable
    }
}

fn server_icon(blob: Option<&str>, format: Option<&str>) -> Stated {
    let bytes = crate::discovery::icon(blob.map(str::to_owned), format.map(str::to_owned))
        .map(|icon| icon.bytes);
    stated(bytes, blob, format)
}

fn avatar(profile: &papo_api::wire::UserProfile) -> Stated {
    let bytes = crate::inline_avatar(profile).ok().flatten();
    stated(
        bytes,
        profile.avatar_blob.as_deref(),
        profile.avatar_format.as_deref(),
    )
}

impl MediaStore {
    /// Keeps the icon an admitted `/server` answer states (its `icon_blob` and `icon_format`)
    /// for `session` at `generation`.
    /// # Errors
    /// Returns a superseded generation, or a file or index failure.
    pub(crate) async fn keep_server_icon(
        &self,
        session: &Session,
        generation: crate::Generation,
        blob: Option<&str>,
        format: Option<&str>,
    ) -> Result<(), MediaError> {
        let stated = server_icon(blob, format);
        let _gate = self.gate.lock().await;
        self.keep(session, generation, MediaSource::ServerIcon, stated)
            .await
    }

    /// Keeps the avatar `profile` (`user`'s) states for `session` at `generation`. It counts
    /// as this launch's fetch of it, and a download of it still running stores nothing.
    /// # Errors
    /// Returns a superseded generation, or a file or index failure.
    pub(crate) async fn keep_avatar(
        &self,
        session: &Session,
        generation: crate::Generation,
        user: crate::Uuid,
        profile: &papo_api::wire::UserProfile,
        current: impl FnOnce() -> bool,
    ) -> Result<(), MediaError> {
        let source = MediaSource::UserAvatar { user };
        let stated = avatar(profile);
        let _gate = self.gate.lock().await;
        session.inner.epochs.validate(generation)?;
        if !current() {
            return Ok(());
        }
        // Only an answer that says what the avatar is stands in for fetching it.
        if !matches!(stated, Stated::Unusable) {
            self.refreshes.claim(session.account(), generation, &source);
        }
        self.keep(session, generation, source, stated).await
    }

    async fn keep(
        &self,
        session: &Session,
        generation: crate::Generation,
        source: MediaSource,
        stated: Stated,
    ) -> Result<(), MediaError> {
        match stated {
            Stated::Picture(bytes) => {
                // What this answer carries is newer than any download already running.
                self.flights
                    .end(session.account(), |flying| *flying == source);
                let digest: [u8; 32] = Sha256::digest(&bytes).into();
                let held = self.reference(session.account(), &source).await?;
                if held.is_some_and(|held| held.digest == digest) {
                    return Ok(());
                }
                let digest = self.install(bytes.into()).await?;
                let reference = Reference {
                    digest,
                    content_type: None,
                    range: None,
                };
                self.grant(session.clone(), generation, source, reference)
                    .await
            }
            Stated::None => self.revoke_current(session, generation, &source).await,
            Stated::Unusable => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Stated, stated};

    #[test]
    fn an_answer_states_a_picture_none_or_nothing_usable() {
        assert!(matches!(
            stated(Some(vec![1, 2, 3]), Some("AQID"), Some("png")),
            Stated::Picture(bytes) if bytes == [1, 2, 3]
        ));
        assert!(matches!(stated(None, None, Some("")), Stated::None));
        assert!(matches!(stated(None, Some(""), Some(" ")), Stated::None));
        // Left out, empty or not decodable: the held picture stays.
        assert!(matches!(stated(None, None, None), Stated::Unusable));
        assert!(matches!(
            stated(Some(Vec::new()), Some(" "), Some("png")),
            Stated::Unusable
        ));
        assert!(matches!(
            stated(None, Some("not base64!"), Some("png")),
            Stated::Unusable
        ));
    }
}
