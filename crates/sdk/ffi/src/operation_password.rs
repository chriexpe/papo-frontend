//! Translation of the shared desktop-derived password-change flow; no native sequencing policy.

use crate::{
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operations::FfiOperations,
};
use papo_sdk_ui::sdk::ChangePasswordRequest;

#[uniffi::export]
impl FfiOperations {
    /// Validates, prepares this account's reset, then changes its password. The original native
    /// form owns its secret text; the SDK retains neither password nor an automatic retry.
    /// # Errors
    /// Preserves pre-dispatch validation, definite rejection and uncertain mutation outcomes.
    pub async fn change_password(
        &self,
        password: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .change_password(ChangePasswordRequest { password })
                .await?,
            |value| FfiOperationValue::Generic {
                value: value.into(),
            },
        ))
    }
}
