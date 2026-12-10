//! Profile edits and caller-owned reset links; no password or reset URL enters ordinary records.

use crate::{
    attachment_edit::FfiCropRect,
    attachments::FfiStagedAttachment,
    identity::{FfiAccountId, parse_uuid},
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operation_wire::{
        FfiUpdateAvatarRequest, FfiUpdateBannerRequest, FfiUpdateStatusRequest,
        FfiUpdateUserRequest,
    },
    operations::FfiOperations,
    secret::SecretBytes,
};
use papo_sdk_ui::sdk::operations::profile as sdk;
use std::sync::Arc;

/// Fields to change after the SDK fetches authoritative profile values for all untouched fields.
#[derive(Clone, uniffi::Record)]
pub struct FfiProfileChange {
    /// Replacement nickname; none preserves the backend value.
    pub nickname: Option<String>,
    /// Replacement status message; none preserves the backend value.
    pub status_message: Option<String>,
    /// Replacement profile description; none preserves the backend value.
    pub description: Option<String>,
    /// Replacement typing phrase; none leaves the field absent from the update.
    pub typing: Option<String>,
}
impl From<FfiProfileChange> for sdk::ProfileChange {
    fn from(value: FfiProfileChange) -> Self {
        Self {
            nickname: value.nickname,
            status_message: value.status_message,
            description: value.description,
            typing: value.typing,
        }
    }
}
/// Caller-owned secret reset URL with the original issuing account and target identity.
#[derive(uniffi::Object)]
pub struct FfiPasswordResetLink {
    inner: sdk::PasswordResetLink,
}
#[uniffi::export]
impl FfiPasswordResetLink {
    /// The verified account/server that issued this link.
    #[must_use]
    pub fn account(&self) -> FfiAccountId {
        self.inner.account().into()
    }
    /// The intended backend user, never a webhook external author.
    #[must_use]
    pub fn target(&self) -> String {
        self.inner.target().to_string()
    }
    /// The verbatim backend expiry timestamp.
    #[must_use]
    pub fn expires_at(&self) -> String {
        self.inner.expires_at().to_owned()
    }
    /// Explicit secret exposure for the host's approved copy/navigation action.
    #[must_use]
    pub fn expose_url(&self) -> SecretBytes {
        SecretBytes(self.inner.expose_url().as_bytes().to_vec())
    }
}
/// Acknowledged backend reset preparation, distinct from consuming a reset token.
#[derive(Clone, uniffi::Enum)]
pub enum FfiPasswordResetPreparation {
    /// The account's self-reset policy was prepared without a link response.
    Prepared,
    /// The owner-only endpoint issued an explicit reset link for its target user.
    Link {
        /// Secret capability; expose its URL only for the requested copy/navigation action.
        link: Arc<FfiPasswordResetLink>,
    },
    /// The SDK supplied a preparation state this binding does not yet represent.
    Unsupported,
}
impl From<sdk::PasswordResetPreparation> for FfiPasswordResetPreparation {
    fn from(value: sdk::PasswordResetPreparation) -> Self {
        match value {
            sdk::PasswordResetPreparation::Prepared => Self::Prepared,
            sdk::PasswordResetPreparation::Link(inner) => Self::Link {
                link: Arc::new(FfiPasswordResetLink { inner }),
            },
            _ => Self::Unsupported,
        }
    }
}
#[uniffi::export]
impl FfiOperations {
    /// Changes this account's password, retaining positive acknowledgment and dispatch uncertainty.
    /// Authentication still owns credential renewal and secure persistence.
    /// # Errors
    /// Returns typed policy rejection, unavailable session or uncertain dispatch; never retries.
    pub async fn change_password(
        &self,
        password: SecretBytes,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        let password = crate::operation_administration::secret_text(password)?;
        Ok(
            self.ack(self.inner.change_password(password).await?, |value| {
                FfiOperationValue::Generic {
                    value: value.into(),
                }
            }),
        )
    }

    /// Revokes only the selected backend connection; a device-list refresh is a separate read.
    /// # Errors
    /// Returns typed policy rejection, unavailable session or uncertain dispatch; never retries.
    pub async fn revoke_connection(
        &self,
        connection_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.revoke_connection(connection_id).await?, |_| {
                FfiOperationValue::Empty
            }),
        )
    }

    /// Saves only the fields `change` sets. The backend replaces nickname, status message and
    /// description together, so the profile is read back first and the fields left unset are
    /// sent as the server holds them; the typing phrase is sent only when it changes, as the
    /// backend keeps it when absent. A saved nickname or status message the read-back does not
    /// state is never guessed: the change is refused instead. Changes of one account run one
    /// at a time, each merged over what the one before it saved.
    /// Backend length and authorization rules apply; no local optimistic profile is published.
    /// # Errors
    /// Returns the read-back's failure, `InvalidData` when it is incomplete, or the save's
    /// typed rejection, stale generation or uncertain dispatch; never retries.
    pub async fn change_profile(
        &self,
        change: FfiProfileChange,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.change_profile(change.into()).await?, |value| {
                FfiOperationValue::Generic {
                    value: value.into(),
                }
            }),
        )
    }
    /// Saves this account's nickname, status message, bio and optional typing phrase.
    /// Backend length and authorization rules apply; no local optimistic profile is published.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain dispatch; never retries.
    pub async fn update_profile(
        &self,
        request: FfiUpdateUserRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.update_profile(request.into()).await?, |value| {
                FfiOperationValue::Generic {
                    value: value.into(),
                }
            }),
        )
    }
    /// Sets persisted presence to backend `away`, `busy`, or absent for automatic presence.
    /// Live presence remains ephemeral and scoped to the connection generation.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain dispatch; never retries.
    pub async fn update_status(
        &self,
        request: FfiUpdateStatusRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.update_status(request.into()).await?, |value| {
                FfiOperationValue::Generic {
                    value: value.into(),
                }
            }),
        )
    }
    /// Uploads an already-encoded avatar. Backend format, 512-pixel and two-MiB limits apply, and
    /// the bytes go as given. Prefer `Self::update_avatar_from_image`, which crops, scales and
    /// encodes through the SDK's one image path; this stays for a client that encodes itself.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain upload; never retries.
    pub async fn update_avatar(
        &self,
        request: FfiUpdateAvatarRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.update_avatar(request.into()).await?, |value| {
                FfiOperationValue::Generic {
                    value: value.into(),
                }
            }),
        )
    }
    /// Uploads an encoded banner, or removes it using the backend's empty banner fields.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain upload; never retries.
    pub async fn update_banner(
        &self,
        request: FfiUpdateBannerRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.update_banner(request.into()).await?, |value| {
                FfiOperationValue::Generic {
                    value: value.into(),
                }
            }),
        )
    }
    /// Turns, crops, scales (512 × 512, covering) and uploads a staged picture as the avatar.
    ///
    /// The picture is re-encoded from pixels, so nothing of the original file but its colour
    /// profile is sent: JPEG when opaque, PNG with transparency, under the backend's two MiB.
    /// `quarter_turns` are clockwise; `crop` is in the picture after orientation and turns.
    /// There is no removal: the backend has none for avatars.
    /// # Errors
    /// Returns `OperationError::Image` when the picture cannot be prepared (nothing is sent),
    /// otherwise as `Self::update_avatar`.
    pub async fn update_avatar_from_image(
        &self,
        source: Arc<FfiStagedAttachment>,
        quarter_turns: u8,
        crop: Option<FfiCropRect>,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        let source = source.capture()?;
        Ok(self.ack(
            self.inner
                .update_avatar_from_image(&source, quarter_turns, crop.map(Into::into))
                .await?,
            |value| FfiOperationValue::Generic {
                value: value.into(),
            },
        ))
    }
    /// Turns, crops, scales (1500 × 500, covering) and uploads a staged picture as the banner.
    /// Re-encoding and limits are those of `Self::update_avatar_from_image`; the backend caps
    /// either side at 2048 pixels and states no ratio, so 3 : 1 is the client's choice.
    /// # Errors
    /// As `Self::update_avatar_from_image`.
    pub async fn update_banner_from_image(
        &self,
        source: Arc<FfiStagedAttachment>,
        quarter_turns: u8,
        crop: Option<FfiCropRect>,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        let source = source.capture()?;
        Ok(self.ack(
            self.inner
                .update_banner_from_image(&source, quarter_turns, crop.map(Into::into))
                .await?,
            |value| FfiOperationValue::Generic {
                value: value.into(),
            },
        ))
    }
    /// Explicitly prepares a self-reset or asks the owner-only backend endpoint for a reset link.
    /// A failed refresh remains a warning on an acknowledged receipt. No link is persisted or sent.
    /// Existing `AuthService` owns password change, reset consumption and connected-session revocation.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain dispatch; never retries.
    pub async fn prepare_password_reset(
        &self,
        target_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .prepare_password_reset(parse_uuid(&target_id)?)
                .await?,
            |value| FfiOperationValue::PasswordReset {
                value: value.into(),
            },
        ))
    }
}
