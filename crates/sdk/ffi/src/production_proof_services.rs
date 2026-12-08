//! Fixed service fixtures for generated consumers; backend policy and production reducers stay unchanged.

use papo_sdk_ui::sdk;
use serde_json::json;

use crate::{
    error::FfiError,
    production_proof::{FfiProductionProof, FfiProofServer},
    production_proof_seed::{CREATED_AT, failure},
};

/// Payload-free observations of the two service routes exercised by the generated proof.
#[derive(Clone, Copy, Default, uniffi::Record)]
pub struct FfiProofServiceRequestCounts {
    /// Channel updates actually received by the selected loopback server.
    pub channel_mutations: u64,
    /// Reaction-user pages requested through the real SDK operation service.
    pub reactor_pages: u64,
}

#[uniffi::export]
impl FfiProductionProof {
    /// Refuses one channel-list refresh after the consumer has finished initial fixture catch-up.
    /// This route override is one-shot, so install it only after unrelated startup requests settle.
    /// The channel mutation still uses the fixture's ordinary successful update handler.
    ///
    /// # Errors
    /// Returns fixture closure, task failure or refusal to install the fixed one-shot response.
    pub async fn fail_next_channel_refresh(&self, server: FfiProofServer) -> Result<(), FfiError> {
        self.with_server(server, |server| async move {
            server
                .fail_next_rest("GET", "/channels", 500)
                .await
                .map_err(failure)
        })
        .await
    }

    /// Consumes bounded request observations without exposing methods, routes, queries or bodies.
    /// A later call returns only observations accumulated since the previous call.
    ///
    /// # Errors
    /// Returns fixture closure or failure to execute the observation task.
    pub async fn take_service_request_counts(
        &self,
        server: FfiProofServer,
    ) -> Result<FfiProofServiceRequestCounts, FfiError> {
        self.with_server(server, |server| async move {
            let mut counts = FfiProofServiceRequestCounts::default();
            for (method, path, _, _) in server.take_operation_requests().await {
                let parts = path.trim_matches('/').split('/').collect::<Vec<_>>();
                match (method.as_str(), parts.as_slice()) {
                    ("PUT", ["channels", _]) => counts.channel_mutations += 1,
                    ("GET", ["channels", _, "messages", _, "reactions"]) => {
                        counts.reactor_pages += 1;
                    }
                    _ => {}
                }
            }
            Ok(counts)
        })
        .await
    }

    /// Prepares two finite raw reaction pages for the first seeded message in this text channel.
    /// Uses the real registration response's user ID without signing in. Call before the first
    /// login: account-local ownership is a silent backend fixture change, so public total events
    /// cannot repair an already-cached message's own-reaction evidence. Kotlin obtains chips from
    /// the resulting authenticated history response before opening its shared reducer.
    ///
    /// # Errors
    /// Rejects an unseeded channel and returns fixture closure,
    /// task failure or invalid deterministic fixture data. No page is returned directly to Kotlin.
    pub async fn prepare_reactors(
        &self,
        server: FfiProofServer,
        channel: u32,
    ) -> Result<(), FfiError> {
        let message = self
            .message_ids(server, channel)?
            .into_iter()
            .next()
            .ok_or(FfiError::InvalidInput)?;
        let channel = self.seed(server).channel(channel)?;
        let other = self.seed(server).author.clone();
        let user = self.registered_user(server).to_owned();
        self.with_server(server, move |server| async move {
            for (glyph, count) in [("👍", 2), ("🔥", 1)] {
                server
                    .set_message_reaction(
                        &message,
                        sdk::operations::interactions::MessageReactionSummary {
                            unicode: Some(glyph.into()),
                            count: Some(count),
                            ..Default::default()
                        },
                    )
                    .await
                    .map_err(failure)?;
            }
            server
                .set_user_reactions(
                    &user,
                    &message,
                    vec![sdk::operations::interactions::MessageUserReaction {
                        id: Some(reaction_id(2)),
                        unicode: Some("👍".into()),
                        ..Default::default()
                    }],
                )
                .await
                .map_err(failure)?;
            let path = format!("/channels/{channel}/messages/{message}/reactions");
            let first = json!({
                "message_id": message,
                "has_more": true,
                "reactions": [{
                    "unicode": "👍", "count": 1,
                    "users": [{"id": reaction_id(1), "user_id": other, "created_at": CREATED_AT}],
                }],
            });
            let second = json!({
                "message_id": message,
                "has_more": false,
                "reactions": [
                    {"unicode": "🔥", "count": 1,
                     "users": [{"id": reaction_id(3), "user_id": other, "created_at": CREATED_AT}]},
                    {"unicode": "👍", "count": 1,
                     "users": [{"id": reaction_id(2), "user_id": user, "created_at": CREATED_AT}]},
                ],
            });
            for page in [first, second] {
                server
                    .queue_operation_response("GET", &path, 200, page)
                    .await
                    .map_err(failure)?;
            }
            Ok(())
        })
        .await
    }

    /// Replaces the fixture account's inbox with one unread row for an existing seeded message.
    /// It emits no platform notification and does not register a push provider or claim delivery.
    ///
    /// # Errors
    /// Rejects an unseeded channel, preserves real login failures, and returns fixture closure,
    /// task failure or failure to admit the fixed backend inbox row.
    pub async fn prepare_notifications(
        &self,
        server: FfiProofServer,
        channel: u32,
    ) -> Result<(), FfiError> {
        let message = self
            .message_ids(server, channel)?
            .into_iter()
            .next()
            .ok_or(FfiError::InvalidInput)?;
        let channel = self.seed(server).channel(channel)?;
        let author = self.seed(server).author.clone();
        let user = self.login(server).await?.inner.account().user();
        self.with_server(server, move |server| async move {
            let row = serde_json::from_value(json!({
                "id": sdk::Uuid::from_u128(0x8000_0000_0000_4000_8000_0000_0000_0001).to_string(),
                "message_id": message,
                "channel_id": channel,
                "author_id": author,
                "message_content": "Fixture inbox row",
                "read": false,
                "created_at": CREATED_AT,
            }))
            .map_err(|_| FfiError::InvalidInput)?;
            server
                .set_notifications(user, vec![row])
                .await
                .map_err(failure)
        })
        .await
    }
}

fn reaction_id(index: u128) -> String {
    sdk::Uuid::from_u128(0x7000_0000_0000_4000_8000_0000_0000_0000 + index).to_string()
}
