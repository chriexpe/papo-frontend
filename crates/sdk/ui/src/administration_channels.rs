//! Existing desktop channel-move grouping; order and positions stay in the shared channel list.

use papo_sdk::Uuid;

/// Categories move among categories; ordinary channels move among channels under the same parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChannelMoveGroup {
    /// Whether this group contains category rows.
    pub category: bool,
    /// Exact optional parent category identity.
    pub parent: Option<Uuid>,
}

/// Desktop's original sibling selector, expressed as an equality key for native lists.
#[must_use]
pub const fn channel_move_group(category: bool, parent: Option<Uuid>) -> ChannelMoveGroup {
    ChannelMoveGroup { category, parent }
}

/// Desktop's initial role access preserves the read/send/voice access of an open channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four independent channel permission inputs"
)]
pub struct NewChannelRoleAccess {
    /// Initially readable.
    pub read: bool,
    /// Initially accepts messages.
    pub send: bool,
    /// Moderation is not initially granted.
    pub delete: bool,
    /// Initially accepts voice connections.
    pub voice: bool,
}

/// Existing desktop Add-role defaults. They remain tentative until a client submits them.
#[must_use]
pub const fn new_channel_role_access() -> NewChannelRoleAccess {
    NewChannelRoleAccess {
        read: true,
        send: true,
        delete: false,
        voice: true,
    }
}
