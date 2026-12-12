//! Translation of the existing shared channel-move sibling selector; no foreign ordering policy.

/// Shared equality key for channels that may move past one another.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelMoveGroup {
    /// Whether the group consists of categories.
    pub category: bool,
    /// Original optional category UUID.
    pub parent: Option<String>,
}

/// Existing desktop sibling grouping for already admitted channel presentation fields.
/// # Errors
/// Refuses a malformed parent UUID.
#[uniffi::export]
pub fn administration_channel_move_group(
    category: bool,
    parent: &Option<String>,
) -> Result<FfiChannelMoveGroup, crate::error::FfiError> {
    let group = papo_sdk_ui::channel_move_group(
        category,
        parent
            .as_deref()
            .map(crate::identity::parse_uuid)
            .transpose()?,
    );
    Ok(FfiChannelMoveGroup {
        category: group.category,
        parent: group.parent.map(|id| id.to_string()),
    })
}

/// Known initial values of the existing shared Add-role form.
#[derive(Clone, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four independent channel permission inputs"
)]
pub struct FfiNewChannelRoleAccess {
    /// Read channel.
    pub read: bool,
    /// Send messages.
    pub send: bool,
    /// Delete messages.
    pub delete: bool,
    /// Connect to voice.
    pub voice: bool,
}

/// Translates existing shared defaults; it does not dispatch an access update.
#[uniffi::export]
#[must_use]
pub fn new_channel_role_access() -> FfiNewChannelRoleAccess {
    let access = papo_sdk_ui::new_channel_role_access();
    FfiNewChannelRoleAccess {
        read: access.read,
        send: access.send,
        delete: access.delete,
        voice: access.voice,
    }
}
