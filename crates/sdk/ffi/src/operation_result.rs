//! Acknowledgment, refresh and exact-source validation are separate foreign facts.

use crate::{
    error::FfiError,
    identity::FfiAccountId,
    image_error::FfiImageError,
    operation_wire::{
        FfiBlockListResponse, FfiChannelDetails, FfiChannelPermissionsResponse,
        FfiChannelUserSetting, FfiDirectConversation, FfiDirectConversationList,
        FfiEmojiDefinition, FfiGenericResponse, FfiPinnedMessage, FfiRoleDefinition,
        FfiRoleListResponse, FfiServerDetails, FfiUpdateChannelPermissionsResponse, FfiUserRole,
        FfiUserSettings, FfiWebhook, FfiWebhookListResponse,
    },
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Operation failure with pre-dispatch preparation separated from ambiguous server outcomes.
#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
pub enum FfiOperationError {
    /// Input cannot be represented by the backend contract; no request was dispatched.
    #[error("invalid operation input")]
    InvalidInput,
    /// The backend response lacks required identity or continuation evidence.
    #[error("invalid operation response")]
    InvalidData,
    /// The authoritative response does not contain the requested resource.
    #[error("operation resource not found")]
    NotFound,
    /// Image preparation failed before dispatch.
    #[error("image preparation failed")]
    Image {
        /// Exact SDK image failure.
        reason: FfiImageError,
    },
    /// A request may have committed; reconcile before an explicitly authorized retry.
    #[error("operation outcome unknown")]
    Unknown {
        /// Failure that prevented a definite acknowledgment or rejection.
        reason: FfiError,
    },
    /// Pre-dispatch lifecycle failure or definite backend rejection.
    #[error("operation session failed")]
    Session {
        /// Original sanitized SDK failure.
        reason: FfiError,
    },
    /// Attachment staging or transformation failed before dispatch.
    #[error("attachment preparation failed")]
    Attachment {
        /// Exact outgoing preparation failure, without creating a durable operation.
        reason: crate::outgoing_errors::FfiOutgoingError,
    },
    /// A pending attachment never produced a usable staged file.
    #[error("attachment staging failed")]
    Staging {
        /// Exact pending staging or preparation failure.
        reason: crate::staging_error::FfiStagingError,
    },
    /// Foreign input or a released native capability was rejected before SDK admission.
    #[error("operation boundary rejected input")]
    Boundary {
        /// Typed boundary failure.
        reason: FfiError,
    },
    /// The SDK supplied an error this binding does not yet represent.
    #[error("unsupported operation failure")]
    Unsupported,
}
impl From<sdk::OperationError> for FfiOperationError {
    fn from(value: sdk::OperationError) -> Self {
        match value {
            sdk::OperationError::InvalidInput => Self::InvalidInput,
            sdk::OperationError::InvalidData => Self::InvalidData,
            sdk::OperationError::NotFound => Self::NotFound,
            sdk::OperationError::Image(reason) => Self::Image {
                reason: reason.into(),
            },
            sdk::OperationError::Unknown(cause) => Self::Unknown {
                reason: cause.into(),
            },
            sdk::OperationError::Session(cause) => Self::Session {
                reason: cause.into(),
            },
            sdk::OperationError::Attachment(reason) => Self::Attachment {
                reason: reason.into(),
            },
            sdk::OperationError::Staging(reason) => Self::Staging {
                reason: reason.into(),
            },
            _ => Self::Unsupported,
        }
    }
}
impl From<FfiError> for FfiOperationError {
    fn from(reason: FfiError) -> Self {
        Self::Boundary { reason }
    }
}

/// Independent projection-refresh failure after the server acknowledged a mutation.
#[derive(Clone, uniffi::Enum)]
pub enum FfiRefreshFault {
    /// A newer resource publication was preserved instead of the fetched response.
    ConcurrentChange,
    /// No backend read endpoint exposes the acknowledged setting.
    Unavailable,
    /// The original account capability ended before refresh completed.
    Closed,
    /// The requesting connection generation was replaced.
    Superseded,
    /// The rebuildable cache could not accept the refresh.
    Cache,
    /// Refresh transport, authorization or response validation failed.
    Request,
    /// The SDK supplied a fault this binding does not yet represent.
    Unsupported,
}
impl From<sdk::RefreshFault> for FfiRefreshFault {
    fn from(value: sdk::RefreshFault) -> Self {
        match value {
            sdk::RefreshFault::ConcurrentChange => Self::ConcurrentChange,
            sdk::RefreshFault::Unavailable => Self::Unavailable,
            sdk::RefreshFault::Closed => Self::Closed,
            sdk::RefreshFault::Superseded => Self::Superseded,
            sdk::RefreshFault::Cache => Self::Cache,
            sdk::RefreshFault::Request => Self::Request,
            _ => Self::Unsupported,
        }
    }
}
/// Local refresh evidence, which never changes a positive server acknowledgment.
#[derive(Clone, uniffi::Enum)]
pub enum FfiRefreshStatus {
    /// The operation has no retained projection to refresh.
    NotRequired,
    /// The authoritative refresh was accepted by the local SDK projection.
    Updated,
    /// The server mutation succeeded but its independent refresh did not.
    Warning {
        /// Typed refresh failure; it is not permission to resend the mutation.
        reason: FfiRefreshFault,
    },
    /// The SDK supplied a refresh state this binding does not yet represent.
    Unsupported,
}
impl From<sdk::RefreshStatus> for FfiRefreshStatus {
    fn from(value: sdk::RefreshStatus) -> Self {
        match value {
            sdk::RefreshStatus::NotRequired => Self::NotRequired,
            sdk::RefreshStatus::Updated => Self::Updated,
            sdk::RefreshStatus::Warning(reason) => Self::Warning {
                reason: reason.into(),
            },
            _ => Self::Unsupported,
        }
    }
}

/// Original account capability and generation; foreign code cannot manufacture a new stamp.
#[derive(uniffi::Object)]
pub struct FfiOperationContext {
    pub(crate) receipt: sdk::OperationReceipt<()>,
    pub(crate) session: sdk::Session,
}
#[uniffi::export]
impl FfiOperationContext {
    /// Original account, independent of the native application's current selection.
    #[must_use]
    pub fn account(&self) -> FfiAccountId {
        self.receipt.account.into()
    }

    /// Diagnostic connection generation; foreign code cannot construct an authority from it.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.receipt.generation.get()
    }

    /// Revalidate before using this result for current presentation or navigation.
    /// # Errors
    /// Returns identity, closure or supersession failures against the retained original session.
    pub fn validate(&self) -> Result<(), FfiOperationError> {
        self.receipt.validate(&self.session).map_err(Into::into)
    }
}

/// A concrete typed response, never serialized JSON or a generic property bag.
#[derive(Clone, uniffi::Enum)]
pub enum FfiOperationValue {
    /// A successful operation with no response payload.
    Empty,
    /// The backend's generic acknowledgment fields.
    Generic {
        /// Concrete typed response for this operation.
        value: FfiGenericResponse,
    },
    /// Authoritative server configuration fields.
    Server {
        /// Concrete typed response for this operation.
        value: FfiServerDetails,
    },
    /// Authoritative channel fields.
    Channel {
        /// Concrete typed response for this operation.
        value: FfiChannelDetails,
    },
    /// The current role-specific channel overrides.
    ChannelPermissions {
        /// Concrete typed response for this operation.
        value: FfiChannelPermissionsResponse,
    },
    /// The acknowledged replacement of one role's channel overrides.
    UpdatedChannelPermissions {
        /// Concrete typed response for this operation.
        value: FfiUpdateChannelPermissionsResponse,
    },
    /// Authoritative role definition and permission evidence.
    Role {
        /// Concrete typed response for this operation.
        value: FfiRoleDefinition,
    },
    /// Current backend role list.
    Roles {
        /// Concrete typed response for this operation.
        value: FfiRoleListResponse,
    },
    /// One acknowledged user-role assignment.
    UserRole {
        /// Concrete typed response for this operation.
        value: FfiUserRole,
    },
    /// The backend account configuration.
    UserSettings {
        /// Concrete typed response for this operation.
        value: FfiUserSettings,
    },
    /// Original account configuration, preserving an omitted backend settings object.
    AccountConfig {
        /// Exact typed configuration when supplied by the backend.
        value: Option<crate::operation_wire::FfiUserConfig>,
    },
    /// The account's backend channel notification setting.
    ChannelSettings {
        /// Concrete typed response for this operation.
        value: FfiChannelUserSetting,
    },
    /// One backend direct conversation without implied history coverage.
    Direct {
        /// Concrete typed response for this operation.
        value: FfiDirectConversation,
    },
    /// The account's visible direct-conversation list.
    Directs {
        /// Concrete typed response for this operation.
        value: FfiDirectConversationList,
    },
    /// The account's outbound block list.
    Blocks {
        /// Concrete typed response for this operation.
        value: FfiBlockListResponse,
    },
    /// An acknowledged server emoji/sticker definition.
    Emoji {
        /// Concrete typed response for this operation.
        value: FfiEmojiDefinition,
    },
    /// Non-secret webhook metadata.
    Webhook {
        /// Concrete typed response for this operation.
        value: FfiWebhook,
    },
    /// The authorized active webhook list.
    Webhooks {
        /// Concrete typed response for this operation.
        value: FfiWebhookListResponse,
    },
    /// A created webhook with an explicitly caller-owned one-time secret.
    CreatedWebhook {
        /// Concrete typed response for this operation.
        value: crate::operation_webhooks::FfiCreatedWebhook,
    },
    /// The original immutable SDK message returned by the backend.
    Message {
        /// Concrete typed response for this operation.
        value: Arc<crate::message::FfiMessage>,
    },
    /// One authoritative pinned-message record.
    Pinned {
        /// Concrete typed response for this operation.
        value: FfiPinnedMessage,
    },
    /// A reactor page with its exact opaque continuation.
    Reactors {
        /// Concrete typed response for this operation.
        value: Arc<crate::operation_interactions::FfiReactorPage>,
    },
    /// An audit page with its exact opaque continuation.
    Audit {
        /// Concrete typed response for this operation.
        value: crate::operation_audit::FfiAuditPage,
    },
    /// Reset preparation or an explicit caller-owned reset-link capability.
    PasswordReset {
        /// Concrete typed response for this operation.
        value: crate::operation_profile::FfiPasswordResetPreparation,
    },
}
/// Whether a value came from a read or a positively acknowledged mutation.
#[derive(Clone, uniffi::Enum)]
pub enum FfiOperationResultKind {
    /// Authoritative read; no mutation acknowledgment is implied.
    Read,
    /// The server positively acknowledged this mutation.
    Acknowledged,
}

/// Typed operation result with retained source identity and independent refresh evidence.
#[derive(Clone, uniffi::Record)]
pub struct FfiOperationResult {
    /// Opaque source capability to revalidate before presentation/navigation.
    pub context: Arc<FfiOperationContext>,
    /// Read-versus-mutation evidence.
    pub kind: FfiOperationResultKind,
    /// Concrete backend response value.
    pub value: FfiOperationValue,
    /// A warning does not reverse the positive server acknowledgment.
    pub refresh: FfiRefreshStatus,
}
/// One ordered batch element; later elements retain their own independent outcomes.
#[derive(Clone, uniffi::Enum)]
pub enum FfiOperationOutcome {
    /// The server acknowledged this individual element.
    Acknowledged {
        /// Original receipt including its separate refresh evidence.
        // Keep each ordered batch row compact; UniFFI lowers Box transparently as the record.
        receipt: Box<FfiOperationResult>,
    },
    /// This element failed or has an explicitly unknown outcome.
    Failed {
        /// Definite rejection/preparation failure or ambiguous dispatch classification.
        reason: FfiOperationError,
    },
}
