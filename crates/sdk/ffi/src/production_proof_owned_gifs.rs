//! Finite GIF route scripts for generated consumers; SDK acquisition and FULL references stay real.

use std::collections::BTreeSet;

use base64::Engine;
use papo_sdk_ui::sdk;
use papo_test_server::EncodedMedia;

use crate::{
    error::FfiError,
    owned_gif::FfiOwnedGifSource,
    production_proof::{FfiProductionProof, FfiProofServer},
    production_proof_seed::failure,
};

#[uniffi::export]
impl FfiProductionProof {
    /// Installs a tiny actual GIF as an authenticated upload or server-relayed image response.
    /// The palette's first red component is `variant`; the one-pixel canvas is otherwise fixed.
    /// This supplies transport data only. The consumer must call SDK acquisition to create a favorite.
    /// # Errors
    /// Returns fixture closure, task failure or refusal of the finite route script.
    pub async fn owned_gif_source(
        &self,
        server: FfiProofServer,
        relay: bool,
        variant: u8,
    ) -> Result<FfiOwnedGifSource, FfiError> {
        let identity = sdk::Uuid::from_u128(
            0x6200_0000_0000_4000_8000_0000_0000_0000
                + u128::from(variant)
                + if relay { 256 } else { 0 },
        );
        let user = self.registered_user(server).to_owned();
        let source = if relay {
            FfiOwnedGifSource::EmbedImage {
                embed: identity.to_string(),
                revision: "owned-gif-proof-revision".into(),
            }
        } else {
            FfiOwnedGifSource::Attachment {
                id: identity.to_string(),
            }
        };
        let path = source_path(&source);
        self.with_server(server, move |server| async move {
            let gif = fixture_gif(variant);
            let bytes = if relay {
                serde_json::to_vec(&serde_json::json!({
                    "id": identity.to_string(), "source_type": "link", "fetch_method": "gif",
                    "image": {"mime_type": "image/gif", "width": 1, "height": 1},
                    "image_data": base64::engine::general_purpose::STANDARD.encode(gif),
                }))
                .map_err(|_| FfiError::InvalidInput)?
            } else {
                gif
            };
            server
                .set_encoded_media(EncodedMedia {
                    path,
                    bytes,
                    users: BTreeSet::from([user]),
                    etag: None,
                    status: 200,
                    content_range: None,
                    ranges: !relay,
                })
                .await
                .map_err(failure)?;
            Ok(source)
        })
        .await
    }

    /// Makes the original route return a real 404. Existing owned lookups must remain local.
    /// # Errors
    /// Returns invalid source identity, fixture closure, task failure or route-script refusal.
    pub async fn deny_owned_gif_source(
        &self,
        server: FfiProofServer,
        source: FfiOwnedGifSource,
    ) -> Result<(), FfiError> {
        let identity = match &source {
            FfiOwnedGifSource::Attachment { id } => id,
            FfiOwnedGifSource::EmbedImage { embed, .. } => embed,
        };
        crate::identity::parse_uuid(identity)?;
        let path = source_path(&source);
        self.with_server(server, move |server| async move {
            server
                .set_encoded_media(EncodedMedia {
                    path,
                    bytes: Vec::new(),
                    users: BTreeSet::new(),
                    etag: None,
                    status: 404,
                    content_range: None,
                    ranges: false,
                })
                .await
                .map_err(failure)
        })
        .await
    }

    /// Refuses one actual outgoing request ambiguously so the consumer must retain its local ID.
    /// No fixture method retries or acknowledges that operation.
    /// # Errors
    /// Returns fixture closure, task failure or one-shot response-script refusal.
    pub async fn fail_next_owned_gif_send(&self, server: FfiProofServer) -> Result<(), FfiError> {
        self.with_server(server, |server| async move {
            server
                .fail_next_rest("POST", "/messages", 503)
                .await
                .map_err(failure)
        })
        .await
    }
}

fn source_path(source: &FfiOwnedGifSource) -> String {
    match source {
        FfiOwnedGifSource::Attachment { id } => format!("/attachments/{id}"),
        FfiOwnedGifSource::EmbedImage { embed, .. } => format!("/embeds/{embed}"),
    }
}

fn fixture_gif(variant: u8) -> Vec<u8> {
    vec![
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, variant, 0, 0, 255, 255, 255,
        0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 0x01, 0, 0x3b,
    ]
}
