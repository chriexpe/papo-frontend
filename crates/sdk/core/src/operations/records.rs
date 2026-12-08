//! Public nested records used by the acknowledged operations API.
//! Reexports let consumers translate the typed public signatures without depending on transport.

pub use papo_api::NullableText;
pub use papo_api::wire::{
    BlockListResponse, ChangeChannelPositionRequest, Channel, ChannelLastMessage,
    ChannelPermissionEntry, ChannelPermissions, ChannelPermissionsResponse, ChannelUserSetting,
    CreateChannelRequest, CreateEmojiRequest, CreateRoleRequest, CreateWebhookRequest,
    DirectConversation, DirectConversationList, Display, Emoji, GenericResponse,
    MessageReactionGroup, MessageReactionUser, Notifications, PinnedMessage, Role,
    RoleListResponse, RolePermissions, RoleSummary, Server, UpdateAvatarRequest,
    UpdateBannerRequest, UpdateChannelPermissionsRequest, UpdateChannelPermissionsResponse,
    UpdateChannelRequest, UpdateChannelUserSettingRequest, UpdateStatusRequest, UpdateUserRequest,
    UpdateUserSettingsRequest, UpdateWebhookIdentityRequest, UserConfig, UserRole, UserSettings,
    UserSummary, Webhook, WebhookListResponse,
};
