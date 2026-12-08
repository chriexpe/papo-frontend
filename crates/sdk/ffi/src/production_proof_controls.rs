//! Scripted loopback operations; every observation still travels through the real SDK boundary.

use std::{collections::BTreeSet, sync::Arc};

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
    /// Requests received by the real loopback outgoing route, including refused attempts.
    pub outgoing_requests: u64,
    /// Messages actually accepted by that route after server-side idempotency handling.
    pub accepted_messages: u64,
    /// Read-state upload requests observed by the backend fixture.
    pub read_requests: u64,
    /// Read-state uploads currently in flight.
    pub inflight_reads: u64,
    /// Largest concurrent read-upload count observed since fixture startup.
    pub max_inflight_reads: u64,
    /// History-page requests handled by the backend fixture.
    pub history_pages: u64,
    /// History rows returned by those page requests.
    pub history_rows: u64,
    /// Authentication refresh requests received by this server.
    pub refresh_requests: u64,
}

#[uniffi::export]
impl FfiProductionProof {
    /// Emits actual message events, including representative parsed text in every row.
    ///
    /// # Errors
    /// Returns invalid channel/count or exhausted fixture identity/time space, a closed fixture,
    /// fixture task failure or failure to publish through the loopback server.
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

    /// Applies a backend edit and emits its real gateway event with a monotonically reserved time.
    ///
    /// # Errors
    /// Rejects content above 16 KiB or exhausted timestamp space, and preserves fixture closure,
    /// task failure or the loopback server's refusal of the edit.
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

    /// Deletes an actual fixture message; `false` means the backend found no matching row.
    ///
    /// # Errors
    /// Returns fixture closure, task failure or a loopback deletion failure.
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

    /// Renames a seeded channel through the fixture's normal typed gateway update.
    ///
    /// # Errors
    /// Rejects an unknown channel index or an empty/name-over-limit value; also preserves fixture
    /// closure and task failure. A missing server row is reported as `false`.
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
    ///
    /// # Errors
    /// Returns fixture closure or failure to execute the server-control task.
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

    /// Disconnects this server's actual sockets without changing its willingness to accept retries.
    ///
    /// # Errors
    /// Returns fixture closure or failure to execute the server-control task.
    pub async fn disconnect_gateway(&self, server: FfiProofServer) -> Result<(), FfiError> {
        self.with_server(server, move |server| async move {
            server.disconnect_gateways();
            Ok(())
        })
        .await
    }

    /// A history response is captured before the barrier signals that it started.
    ///
    /// # Errors
    /// Returns an invalid channel index, fixture closure, task failure or inability to install the
    /// next-response barrier. Releasing the returned handle never invents a history response.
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
    ///
    /// # Errors
    /// Returns an invalid channel index, fixture closure, task failure or barrier-installation failure.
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
    ///
    /// # Errors
    /// Returns fixture closure, task failure or inability to install the verification barrier.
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
    ///
    /// # Errors
    /// Returns an invalid channel index, fixture closure, task failure or barrier-installation failure.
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
    ///
    /// # Errors
    /// Rejects zero or more than 32 MiB, and preserves fixture closure, task failure or inability
    /// to install the encoded response. The result does not bypass SDK media admission.
    pub async fn media_source(
        &self,
        server: FfiProofServer,
        size_bytes: u32,
    ) -> Result<FfiMediaSource, FfiError> {
        if size_bytes == 0 || size_bytes > 32 * 1024 * 1024 {
            return Err(FfiError::InvalidInput);
        }
        let id = papo_sdk_ui::sdk::Uuid::from_u128(
            0x5000_0000_0000_4000_8000_0000_0000_0000 + u128::from(size_bytes),
        )
        .to_string();
        self.with_server(server, move |server| async move {
            server
                .set_encoded_media(EncodedMedia {
                    path: format!("/attachments/{id}"),
                    bytes: (0..size_bytes).map(|index| (index % 251) as u8).collect(),
                    users: BTreeSet::default(),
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
    ///
    /// # Errors
    /// Rejects an index above 10,000 and preserves fixture closure, task failure or server rejection.
    pub async fn add_member(&self, server: FfiProofServer, index: u32) -> Result<(), FfiError> {
        if index > 10_000 {
            return Err(FfiError::InvalidInput);
        }
        self.with_server(server, move |server| async move {
            server
                .set_profile(papo_sdk_ui::sdk::UserProfile {
                    id: Some(
                        papo_sdk_ui::sdk::Uuid::from_u128(
                            0x6000_0000_0000_4000_8000_0000_0000_0000 + u128::from(index),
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

    /// Reads actual request/acceptance counters without exposing content, addresses or credentials.
    ///
    /// # Errors
    /// Returns fixture closure or failure to execute the counter-read task.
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
