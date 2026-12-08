//! Typed account operations; the shared SDK owns dispatch, authorization and refresh semantics.

use crate::{
    identity::parse_uuid,
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operation_wire::{FfiCreateRoleRequest, FfiRoleDefinition, FfiRolePermissions},
    operations::FfiOperations,
};

#[uniffi::export]
impl FfiOperations {
    /// Reads current role definitions. No member roster is fetched.
    /// # Errors
    /// Returns a typed backend, decoding or current-session error.
    pub async fn roles(&self) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.read(self.inner.roles().await?, |value| {
            FfiOperationValue::Roles {
                value: value.into(),
            }
        }))
    }
    /// Creates a role and its optional initial member assignments in the backend's transaction.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn create_role(
        &self,
        request: FfiCreateRoleRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.create_role(request.into()).await?, |value| {
                FfiOperationValue::Role {
                    value: value.into(),
                }
            }),
        )
    }
    /// Explicitly replaces name, color and all eight permissions. No rename-only route is fabricated.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn update_role(
        &self,
        role_id: String,
        update: FfiRoleReplacement,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .update_role(parse_uuid(&role_id)?, update.try_into()?)
                .await?,
            |value| FfiOperationValue::Role {
                value: value.into(),
            },
        ))
    }
    /// Deletes a role and its backend assignments and overrides atomically.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn delete_role(
        &self,
        role_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.delete_role(parse_uuid(&role_id)?).await?, |()| {
                FfiOperationValue::Empty
            }),
        )
    }
    /// Assigns one role; current-user or owner restrictions are decided by the backend.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn assign_role(
        &self,
        user_id: String,
        role_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .assign_role(parse_uuid(&user_id)?, parse_uuid(&role_id)?)
                .await?,
            |value| FfiOperationValue::UserRole {
                value: value.into(),
            },
        ))
    }
    /// Removes one assignment without refetching the member roster.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn remove_role(
        &self,
        user_id: String,
        role_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .remove_role(parse_uuid(&user_id)?, parse_uuid(&role_id)?)
                .await?,
            |()| FfiOperationValue::Empty,
        ))
    }
}

/// Complete role replacement. Missing permission evidence is rejected by the SDK.
#[derive(Clone, uniffi::Record)]
pub struct FfiRoleReplacement {
    /// Complete replacement role name.
    pub name: String,
    /// Replacement color, or absence of a color.
    pub color: Option<String>,
    /// All eight backend permissions must have known values.
    pub permissions: FfiRolePermissions,
}
impl TryFrom<FfiRoleReplacement> for papo_sdk_ui::sdk::operations::roles::RoleUpdate {
    type Error = FfiOperationError;
    fn try_from(value: FfiRoleReplacement) -> Result<Self, Self::Error> {
        let permissions: papo_sdk_ui::sdk::operations::roles::RolePermissions =
            value.permissions.into();
        Ok(Self {
            name: value.name,
            color: value.color,
            permissions: (&permissions).try_into()?,
        })
    }
}
/// SDK rename preparation retains every known permission, including webhook management.
/// Fetch the current role before calling; the backend provides no compare-and-swap guard.
/// # Errors
/// Returns `InvalidData` if any required permission is absent rather than clearing it implicitly.
#[uniffi::export]
pub fn role_rename(
    current: FfiRoleDefinition,
    name: String,
) -> Result<FfiRoleReplacement, FfiOperationError> {
    let update = papo_sdk_ui::sdk::operations::roles::RoleUpdate::rename(&current.into(), name)?;
    let permissions: papo_sdk_ui::sdk::operations::roles::RolePermissions =
        update.permissions.into();
    Ok(FfiRoleReplacement {
        name: update.name,
        color: update.color,
        permissions: permissions.into(),
    })
}
