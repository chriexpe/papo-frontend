//! The existing desktop password-change sequence, shared by native clients. Owns validation and
//! prepare-then-change ordering; authentication still owns sign-in and any explicit later login.

use papo_api::wire::{ChangePasswordRequest, GenericResponse};

use super::{OperationError, OperationReceipt, Operations, Refresh};

/// The existing desktop/backend minimum, measured in Unicode scalar values rather than bytes.
pub const NEW_PASSWORD_MIN_CHARS: usize = 8;

/// Existing desktop password admission: at least eight characters, an uppercase letter and a
/// non-alphanumeric, non-whitespace symbol. Check before preparing the account's reset flag.
#[must_use]
pub fn password_rules_met(password: &str) -> bool {
    password.chars().count() >= NEW_PASSWORD_MIN_CHARS
        && password.chars().any(char::is_uppercase)
        && password
            .chars()
            .any(|character| !character.is_alphanumeric() && !character.is_whitespace())
}

impl Operations {
    /// Prepares this exact account's reset, then changes its password once. This adopts the
    /// desktop's existing two requests and keeps both in one original connection generation.
    /// The backend may end every authenticated session, including this one. A caller choosing
    /// to sign in again must perform that separate authentication after positive acknowledgment.
    /// No password is retained by the SDK or included in an error or receipt.
    /// # Errors
    /// Invalid input is refused before either request. Preparation failure prevents the change;
    /// uncertain dispatch at either stage remains Unknown and is never retried automatically.
    pub async fn change_password(
        &self,
        request: ChangePasswordRequest,
    ) -> Result<OperationReceipt<GenericResponse>, OperationError> {
        if !password_rules_met(&request.password) {
            return Err(OperationError::InvalidInput);
        }
        let original = self.for_batch();
        let user = original.session.account().user();
        original.prepare_password_reset(user).await?;
        original
            .mutate(
                move |rest| async move { rest.change_password(user, &request).await },
                Refresh::None,
            )
            .await
    }
}
