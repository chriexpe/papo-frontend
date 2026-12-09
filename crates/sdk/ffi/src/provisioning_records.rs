//! Typed initial-server input, acknowledgment and cleanup, preserving optional wire evidence.

use papo_sdk_ui::sdk;

use crate::{
    auth::FfiAuthError,
    error::FfiError,
    provisioning::{FfiServerSetupError, secret_text},
    secret::SecretBytes,
};

/// Initial server fields validated by the backend; omitted values retain their wire meaning.
#[derive(Clone, uniffi::Record)]
pub struct FfiCreateServerRequest {
    /// Initial server name.
    pub name: String,
    /// Optional backend-encoded icon bytes, matching the shared typed API contract.
    pub icon_blob: Option<String>,
    /// Optional declared icon format.
    pub icon_format: Option<String>,
    /// Optional UTF-8 shared-server password, excluded from ordinary formatting.
    pub password: Option<SecretBytes>,
    /// Requested public-access flag. None is sent absent, without an invented default.
    pub public: Option<bool>,
}

impl FfiCreateServerRequest {
    pub(crate) fn into_sdk(self) -> Result<sdk::CreateServerRequest, FfiServerSetupError> {
        Ok(sdk::CreateServerRequest {
            name: self.name,
            icon_blob: self.icon_blob,
            icon_format: self.icon_format,
            password: self.password.map(secret_text).transpose()?,
            public: self.public,
        })
    }
}

/// Exact creation acknowledgment. It does not supply public-discovery or signed-in readiness.
#[derive(Clone, uniffi::Record)]
pub struct FfiCreatedServer {
    /// Optional backend server UUID, independent of the SDK's canonical-address identity.
    pub id: Option<String>,
    /// Optional acknowledged name.
    pub name: Option<String>,
    /// Optional backend-encoded icon bytes.
    pub icon_blob: Option<String>,
    /// Optional acknowledged icon format.
    pub icon_format: Option<String>,
    /// Optional owner UUID; if present the SDK verified it matches the bootstrap login.
    pub owner_id: Option<String>,
    /// Optional owner username as supplied by the backend.
    pub owner_username: Option<String>,
    /// Optional verbatim backend creation timestamp.
    pub created_at: Option<String>,
}

impl From<sdk::CreateServerResponse> for FfiCreatedServer {
    fn from(value: sdk::CreateServerResponse) -> Self {
        Self {
            id: value.id,
            name: value.name,
            icon_blob: value.icon_blob,
            icon_format: value.icon_format,
            owner_id: value.owner_id,
            owner_username: value.owner_username,
            created_at: value.created_at,
        }
    }
}

/// Independent cleanup outcome for the temporary setup-only credential.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiSetupCredentialCleanup {
    /// No login was dispatched, or definite refusal left no user cookie.
    NotRequired,
    /// The exact temporary credential's logout was acknowledged.
    Revoked,
    /// Cleanup could not be confirmed; no credential was persisted by the SDK.
    Unconfirmed,
    /// A future cleanup state this binding cannot represent.
    Unsupported,
}

/// Creation result without an automatic retry or inferred account readiness.
#[derive(Clone, uniffi::Enum)]
pub enum FfiServerSetupResult {
    /// The backend acknowledged creation; cleanup may independently be unconfirmed.
    Created {
        /// Original typed optional acknowledgment fields.
        response: FfiCreatedServer,
    },
    /// Exact backend setup-once conflict; it does not establish who configured the server.
    AlreadyConfigured,
    /// Bootstrap login or identity verification failed before creation dispatch.
    AuthenticationFailed {
        /// Shared authentication classification and exact sanitized cause.
        reason: FfiAuthError,
    },
    /// Creation was not dispatched.
    NotDispatched {
        /// Original request or client admission failure.
        reason: FfiError,
    },
    /// The backend definitely refused the creation request.
    Rejected {
        /// Exact backend rejection; backend validation remains authoritative.
        reason: FfiError,
    },
    /// Creation may have succeeded; no automatic replay is permitted.
    Unknown {
        /// Original timeout, transport, lifecycle or invalid-acknowledgment cause.
        reason: FfiError,
    },
    /// A future SDK result this binding cannot represent.
    Unsupported,
}

/// One original-server creation result and separate ephemeral credential cleanup.
#[derive(Clone, uniffi::Record)]
pub struct FfiServerSetupOutcome {
    /// Canonical server identity captured by discovery; no saved registry row is implied.
    pub server_id: String,
    /// Creation acknowledgment, refusal or uncertainty.
    pub result: FfiServerSetupResult,
    /// Whether remote temporary-cookie revocation was confirmed.
    pub credentials: FfiSetupCredentialCleanup,
}

impl From<sdk::ServerSetupOutcome> for FfiServerSetupOutcome {
    fn from(value: sdk::ServerSetupOutcome) -> Self {
        Self {
            server_id: value.server.to_string(),
            result: match value.result {
                sdk::ServerSetupResult::Created(response) => FfiServerSetupResult::Created {
                    response: response.into(),
                },
                sdk::ServerSetupResult::AlreadyConfigured => {
                    FfiServerSetupResult::AlreadyConfigured
                }
                sdk::ServerSetupResult::AuthenticationFailed(reason) => {
                    FfiServerSetupResult::AuthenticationFailed {
                        reason: reason.into(),
                    }
                }
                sdk::ServerSetupResult::NotDispatched(reason) => {
                    FfiServerSetupResult::NotDispatched {
                        reason: reason.into(),
                    }
                }
                sdk::ServerSetupResult::Rejected(reason) => FfiServerSetupResult::Rejected {
                    reason: reason.into(),
                },
                sdk::ServerSetupResult::Unknown(reason) => FfiServerSetupResult::Unknown {
                    reason: reason.into(),
                },
                _ => FfiServerSetupResult::Unsupported,
            },
            credentials: match value.credentials {
                sdk::SetupCredentialCleanup::NotRequired => FfiSetupCredentialCleanup::NotRequired,
                sdk::SetupCredentialCleanup::Revoked => FfiSetupCredentialCleanup::Revoked,
                sdk::SetupCredentialCleanup::Unconfirmed => FfiSetupCredentialCleanup::Unconfirmed,
                _ => FfiSetupCredentialCleanup::Unsupported,
            },
        }
    }
}
