//! Finite push-response controls on the existing loopback fixture; removal policy stays in production SDK owners.

use crate::{
    error::FfiError,
    production_proof::{FfiProductionProof, FfiProofServer},
    production_proof_seed::failure,
    secret::SecretBytes,
};

/// One explicit fixture response, without a real provider or push delivery service.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiProofPushDeleteReply {
    /// A generic proxy-style 404 without the backend's owner-scoped problem document.
    BareNotFound,
    /// An unavailable response that cannot establish the mutation outcome.
    Unavailable,
    /// An unexpected 202, which is not the backend's confirmed 204 acknowledgment.
    UnexpectedAccepted,
}

#[uniffi::export]
impl FfiProductionProof {
    /// Scripts one actual DELETE response without altering the fixture's registration row.
    /// # Errors
    /// Returns a retired fixture or bounded script-admission failure.
    pub async fn script_push_delete(
        &self,
        server: FfiProofServer,
        reply: FfiProofPushDeleteReply,
    ) -> Result<(), FfiError> {
        let status = match reply {
            FfiProofPushDeleteReply::BareNotFound => 404,
            FfiProofPushDeleteReply::Unavailable => 503,
            FfiProofPushDeleteReply::UnexpectedAccepted => 202,
        };
        self.with_server(server, move |server| async move {
            server
                .queue_operation_response(
                    "DELETE",
                    "/users/me/push-device",
                    status,
                    serde_json::Value::Null,
                )
                .await
                .map_err(failure)
        })
        .await
    }

    /// Reads only the fixture owner identity for an explicitly supplied synthetic token.
    /// The token crosses the same redacted foreign type used by production registration.
    /// # Errors
    /// Returns invalid UTF-8 or a retired fixture; provider delivery is never contacted.
    pub async fn push_owner(
        &self,
        server: FfiProofServer,
        token: SecretBytes,
    ) -> Result<Option<String>, FfiError> {
        let token = String::from_utf8(token.0).map_err(|_| FfiError::InvalidInput)?;
        self.with_server(server, move |server| async move {
            Ok(server.push_owner(&token).await)
        })
        .await
    }
}
