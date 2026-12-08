//! Authorized search pages scripted over the existing loopback history, without a fixture search engine.

use papo_sdk_ui::sdk;

use crate::{
    error::FfiError,
    production_proof::{FfiProductionProof, FfiProofServer},
    production_proof_seed::failure,
};

#[uniffi::export]
impl FfiProductionProof {
    /// Adds silent history rows and scripts the same exact tuples as this fixture account's search page.
    ///
    /// The existing backend fixture supplies pagination only. It does not implement full-text,
    /// date, permission or presentation policy; the generated consumer still calls the real SDK.
    /// Returns the inserted message IDs in chronological order for identity assertions.
    ///
    /// # Errors
    /// Returns invalid channel/count, fixture authentication or lifecycle failure, or refusal of
    /// the typed history/search seed by the existing loopback server.
    pub async fn prepare_search(
        &self,
        server: FfiProofServer,
        channel: u32,
        count: u32,
    ) -> Result<Vec<String>, FfiError> {
        let session = self.login(server).await?;
        let user = session.inner.account().user();
        let channel_id = self.seed(server).channel(channel)?;
        let messages = self.seed(server).publish(channel, count)?;
        let rows = messages
            .iter()
            .map(|message| sdk::SearchResult {
                r#type: Some("message".into()),
                id: message.id.clone(),
                content: message.content.clone(),
                channel_id: message.channel_id.clone(),
                channel_name: Some(format!("boundary-channel-{channel:04}")),
                author_id: message.author_id.clone(),
                author_username: Some("member-00000".into()),
                created_at: message.created_at.clone(),
                ..sdk::SearchResult::default()
            })
            .collect();
        let ids = messages
            .iter()
            .map(|message| message.id.clone().ok_or(FfiError::InvalidInput))
            .collect::<Result<Vec<_>, _>>()?;
        self.with_server(server, move |server| async move {
            server
                .seed_messages(&channel_id, messages)
                .await
                .map_err(failure)?;
            server
                .set_search_results(user, rows)
                .await
                .map_err(failure)?;
            Ok(ids)
        })
        .await
    }

    /// Replaces a fixture message's embeds through the existing typed gateway update.
    /// Detached viewers retain their original message while the SDK applies this embed change.
    ///
    /// # Errors
    /// Rejects a title above 16 KiB, a missing/invalid message, or a closed/failed fixture.
    pub async fn set_message_embed_title(
        &self,
        server: FfiProofServer,
        message_id: String,
        title: String,
    ) -> Result<(), FfiError> {
        if title.len() > 16 * 1024 {
            return Err(FfiError::InvalidInput);
        }
        self.with_server(server, move |server| async move {
            server
                .set_message_embeds(
                    &message_id,
                    vec![sdk::Embed {
                        source_type: Some("custom".into()),
                        title: Some(title),
                        ..sdk::Embed::default()
                    }],
                )
                .await
                .map_err(failure)
        })
        .await
    }
}
