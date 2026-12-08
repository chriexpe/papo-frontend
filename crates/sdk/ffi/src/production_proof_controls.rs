//! Scripted loopback operations; every observation still travels through the real SDK boundary.

use std::sync::Arc;

use papo_test_server::EncodedMedia;

use crate::{
    error::FfiError,
    media_source::FfiMediaSource,
    production_proof::{FfiProductionProof, FfiProofServer},
    production_proof_hold::FfiProofHold,
    production_proof_seed::{CREATED_AT, failure},
};

/// Payload-free counters used to prove admission and bounded read-upload behavior.
#[derive(Clone, uniffi::Record)]
pub struct FfiProofRequestCounts {
    pub outgoing_requests: u64,
    pub accepted_messages: u64,
    pub read_requests: u64,
    pub inflight_reads: u64,
    pub max_inflight_reads: u64,
    pub history_pages: u64,
    pub history_rows: u64,
    pub refresh_requests: u64,
}

#[uniffi::export]
impl FfiProductionProof {
    /// Emits actual message events, including representative parsed text in every row.
    pub async fn publish_messages(
        &self,
        server: FfiProofServer,
        channel: u32,
        count: u32,
    ) -> Result<Vec<String>, FfiError> {
        let messages = self.seed(server).publish(channel, count)?;
        self.with_server(server, move |server| async move {
            let mut ids = Vec::with_capacity(messages.len());
            for message in messages {
                ids.push(message.id.clone().ok_or(FfiError::InvalidInput)?);
                server.publish_message(message).await.map_err(failure)?;
            }
            Ok(ids)
        })
        .await
    }

    pub async fn edit_message(
        &self,
        server: FfiProofServer,
        id: String,
        content: String,
    ) -> Result<(), FfiError> {
        if content.len() > 16 * 1024 {
            return Err(FfiError::InvalidInput);
        }
        let edited_at = self.seed(server).edit_time()?;
        self.with_server(server, move |server| async move {
            server
                .edit_message(&id, &content, &edited_at)
                .await
                .map_err(failure)
        })
        .await
    }

    pub async fn delete_message(
        &self,
        server: FfiProofServer,
        id: String,
    ) -> Result<bool, FfiError> {
        self.with_server(server, move |server| async move {
            server.delete_message(&id).await.map_err(failure)
        })
        .await
    }

    pub async fn rename_channel(
        &self,
        server: FfiProofServer,
        index: u32,
        name: String,
    ) -> Result<bool, FfiError> {
        if name.is_empty() || name.len() > 128 {
            return Err(FfiError::InvalidInput);
        }
        let id = self.seed(server).channel(index)?;
        self.with_server(server, move |server| async move {
            Ok(server.rename_channel(&id, &name).await)
        })
        .await
    }

    /// Disabling acceptance before disconnecting makes a deterministic unavailable server.
    pub async fn set_gateway_available(
        &self,
        server: FfiProofServer,
        available: bool,
    ) -> Result<(), FfiError> {
        self.with_server(server, move |server| async move {
            server.set_gateway_accepting(available).await;
            Ok(())
        })
        .await
    }

    pub async fn disconnect_gateway(&self, server: FfiProofServer) -> Result<(), FfiError> {
        self.with_server(server, move |server| async move {
            server.disconnect_gateways();
            Ok(())
        })
        .await
    }

    /// A history response is captured before the barrier signals that it started.
    pub async fn hold_history(
        &self,
        server: FfiProofServer,
        channel: u32,
    ) -> Result<Arc<FfiProofHold>, FfiError> {
        let channel = self.seed(server).channel(channel)?;
        let hold = self
            .with_server(server, move |server| async move {
                server
                    .hold_next_rest("GET", &format!("/channels/{channel}/messages"))
                    .await
                    .map_err(failure)
            })
            .await?;
        self.make_hold(hold)
    }

    /// Holds the next mutation before reading its body, enabling durable-admission cancellation
    /// and restart tests without inventing an outgoing receipt or bypassing the SDK dispatcher.
    pub async fn hold_send(
        &self,
        server: FfiProofServer,
        channel: u32,
    ) -> Result<Arc<FfiProofHold>, FfiError> {
        self.seed(server).channel(channel)?;
        let hold = self
            .with_server(server, move |server| async move {
                server
                    .hold_next_request("POST", "/messages")
                    .await
                    .map_err(failure)
            })
            .await?;
        self.make_hold(hold)
    }

    /// Holds saved-account verification on one server while the other starts independently.
    pub async fn hold_verification(
        &self,
        server: FfiProofServer,
    ) -> Result<Arc<FfiProofHold>, FfiError> {
        let hold = self
            .with_server(server, move |server| async move {
                server
                    .hold_next_rest("GET", "/auth/whoami")
                    .await
                    .map_err(failure)
            })
            .await?;
        self.make_hold(hold)
    }

    /// Holds a read acknowledgement after the server has accepted it.
    pub async fn hold_read(
        &self,
        server: FfiProofServer,
        channel: u32,
    ) -> Result<Arc<FfiProofHold>, FfiError> {
        let channel = self.seed(server).channel(channel)?;
        let hold = self
            .with_server(server, move |server| async move {
                server
                    .hold_next_rest("PUT", &format!("/channels/{channel}/read"))
                    .await
                    .map_err(failure)
            })
            .await?;
        self.make_hold(hold)
    }

    /// Synthetic encoded bytes stay on the native test server. Production consumers read them
    /// only through the existing bounded media stream; expected byte at offset n is n mod 251.
    pub async fn media_source(
        &self,
        server: FfiProofServer,
        size_bytes: u32,
    ) -> Result<FfiMediaSource, FfiError> {
        if size_bytes == 0 || size_bytes > 32 * 1024 * 1024 {
            return Err(FfiError::InvalidInput);
        }
        let id = papo_sdk_ui::sdk::Uuid::from_u128(
            0x50000000000040008000000000000000 + u128::from(size_bytes),
        )
        .to_string();
        self.with_server(server, move |server| async move {
            server
                .set_encoded_media(EncodedMedia {
                    path: format!("/attachments/{id}"),
                    bytes: (0..size_bytes).map(|index| (index % 251) as u8).collect(),
                    users: Default::default(),
                    etag: None,
                    status: 200,
                    content_range: None,
                    ranges: true,
                })
                .await
                .map_err(failure)?;
            Ok(FfiMediaSource::Attachment { id })
        })
        .await
    }

    /// Emits a new lightweight member through the real typed gateway contract.
    pub async fn add_member(&self, server: FfiProofServer, index: u32) -> Result<(), FfiError> {
        if index > 10_000 {
            return Err(FfiError::InvalidInput);
        }
        self.with_server(server, move |server| async move {
            server
                .set_profile(papo_sdk_ui::sdk::UserProfile {
                    id: Some(
                        papo_sdk_ui::sdk::Uuid::from_u128(
                            0x60000000000040008000000000000000 + u128::from(index),
                        )
                        .to_string(),
                    ),
                    username: Some(format!("boundary-added-{index:05}")),
                    created_at: Some(CREATED_AT.into()),
                    ..Default::default()
                })
                .await
                .map_err(failure)
        })
        .await
    }

    pub async fn request_counts(
        &self,
        server: FfiProofServer,
    ) -> Result<FfiProofRequestCounts, FfiError> {
        self.with_server(server, move |server| async move {
            let outgoing = server.outgoing_request_counts().await;
            let reads = server.read_request_counts().await;
            Ok(FfiProofRequestCounts {
                outgoing_requests: outgoing.requests,
                accepted_messages: outgoing.accepted,
                read_requests: reads.uploads as u64,
                inflight_reads: reads.inflight as u64,
                max_inflight_reads: reads.max_inflight as u64,
                history_pages: reads.history_pages as u64,
                history_rows: reads.history_rows as u64,
                refresh_requests: server.refresh_requests().await,
            })
        })
        .await
    }
}
