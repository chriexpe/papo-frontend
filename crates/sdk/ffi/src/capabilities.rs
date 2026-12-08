//! Current capability observations retain unavailable evidence; clients render the shared gates.
use crate::{error::FfiError, identity::parse_uuid, session::FfiSession, subscription::PullStream};
use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Shared SDK permission facts; backend authorization is still authoritative.
#[derive(Clone, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "These are independent shared capability facts, not exclusive states."
)]
pub struct FfiGlobalPermissions {
    /// Whether this account is the server owner.
    pub owner: bool,
    /// May offer server management controls.
    pub manage_server: bool,
    /// May offer channel management controls.
    pub manage_channels: bool,
    /// May offer role management controls.
    pub manage_roles: bool,
    /// May offer webhook management controls.
    pub manage_webhooks: bool,
    /// May offer moderation controls, subject to target eligibility.
    pub ban_members: bool,
    /// Global message-pinning permission input.
    pub pin_message: bool,
    /// May offer an everyone mention.
    pub everyone_message: bool,
    /// Global attachment-sending permission input.
    pub send_attachment: bool,
}
impl From<sdk::permissions::GlobalPermissions> for FfiGlobalPermissions {
    fn from(value: sdk::permissions::GlobalPermissions) -> Self {
        Self {
            owner: value.owner,
            manage_server: value.manage_server,
            manage_channels: value.manage_channels,
            manage_roles: value.manage_roles,
            manage_webhooks: value.manage_webhooks,
            ban_members: value.ban_members,
            pin_message: value.pin_message,
            everyone_message: value.everyone_message,
            send_attachment: value.send_attachment,
        }
    }
}
/// Typed availability; absent input never becomes a false permission grant.
#[derive(Clone, uniffi::Enum)]
pub enum FfiGlobalPermissionsState {
    /// Fresh shared evidence is available.
    Available {
        /// Exact shared permission or capability facts.
        value: FfiGlobalPermissions,
    },
    /// Required evidence is absent or stale; no permission is inferred.
    Unavailable,
}
impl From<Result<sdk::permissions::GlobalPermissions, sdk::permissions::PermissionDataError>>
    for FfiGlobalPermissionsState
{
    fn from(
        value: Result<sdk::permissions::GlobalPermissions, sdk::permissions::PermissionDataError>,
    ) -> Self {
        match value {
            Ok(value) => Self::Available {
                value: value.into(),
            },
            Err(_) => Self::Unavailable,
        }
    }
}

/// Shared SDK permission facts; backend authorization is still authoritative.
#[derive(Clone, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "These are independent shared capability facts, not exclusive states."
)]
pub struct FfiChannelCapabilities {
    /// May read this channel under current shared evidence.
    pub read: bool,
    /// May offer ordinary text sending.
    pub send: bool,
    /// May offer attachment sending.
    pub attach: bool,
    /// May offer pinning a message.
    pub pin: bool,
    /// May offer removing a message pin.
    pub unpin: bool,
    /// May offer adding a reaction.
    pub add_reaction: bool,
    /// May offer removing an own reaction.
    pub remove_reaction: bool,
    /// May publish typing for this conversation.
    pub type_here: bool,
    /// May offer connecting to this voice channel.
    pub connect_voice: bool,
    /// May offer moderation deletion for other authors.
    pub delete_others: bool,
    /// Whether this capability describes an admitted direct conversation.
    pub direct: bool,
}
impl From<ui::ChannelCapabilities> for FfiChannelCapabilities {
    fn from(value: ui::ChannelCapabilities) -> Self {
        Self {
            read: value.read,
            send: value.send,
            attach: value.attach,
            pin: value.pin,
            unpin: value.unpin,
            add_reaction: value.add_reaction,
            remove_reaction: value.remove_reaction,
            type_here: value.type_here,
            connect_voice: value.connect_voice,
            delete_others: value.delete_others,
            direct: value.direct,
        }
    }
}
impl From<FfiChannelCapabilities> for ui::ChannelCapabilities {
    fn from(value: FfiChannelCapabilities) -> Self {
        Self {
            read: value.read,
            send: value.send,
            attach: value.attach,
            pin: value.pin,
            unpin: value.unpin,
            add_reaction: value.add_reaction,
            remove_reaction: value.remove_reaction,
            type_here: value.type_here,
            connect_voice: value.connect_voice,
            delete_others: value.delete_others,
            direct: value.direct,
        }
    }
}
/// Typed availability; absent input never becomes a false permission grant.
#[derive(Clone, uniffi::Enum)]
pub enum FfiChannelCapabilitiesState {
    /// Fresh shared evidence is available.
    Available {
        /// Exact shared permission or capability facts.
        value: FfiChannelCapabilities,
    },
    /// Required evidence is absent or stale; no permission is inferred.
    Unavailable,
}
impl From<Result<ui::ChannelCapabilities, sdk::permissions::PermissionDataError>>
    for FfiChannelCapabilitiesState
{
    fn from(value: Result<ui::ChannelCapabilities, sdk::permissions::PermissionDataError>) -> Self {
        match value {
            Ok(value) => Self::Available {
                value: value.into(),
            },
            Err(_) => Self::Unavailable,
        }
    }
}

/// Shared SDK permission facts; backend authorization is still authoritative.
#[derive(Clone, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "These are independent shared capability facts, not exclusive states."
)]
pub struct FfiServerCapabilities {
    /// May offer server management.
    pub manage_server: bool,
    /// May offer channel management.
    pub manage_channels: bool,
    /// May offer role management.
    pub manage_roles: bool,
    /// May offer webhook management.
    pub manage_webhooks: bool,
    /// May offer banning an eligible person other than the owner.
    pub ban_nonowner: bool,
    /// May offer password reset for an eligible other person.
    pub reset_other_password: bool,
}
impl From<ui::ServerCapabilities> for FfiServerCapabilities {
    fn from(value: ui::ServerCapabilities) -> Self {
        Self {
            manage_server: value.manage_server,
            manage_channels: value.manage_channels,
            manage_roles: value.manage_roles,
            manage_webhooks: value.manage_webhooks,
            ban_nonowner: value.ban_nonowner,
            reset_other_password: value.reset_other_password,
        }
    }
}
/// Typed availability; absent input never becomes a false permission grant.
#[derive(Clone, uniffi::Enum)]
pub enum FfiServerCapabilitiesState {
    /// Fresh shared evidence is available.
    Available {
        /// Exact shared permission or capability facts.
        value: FfiServerCapabilities,
    },
    /// Required evidence is absent or stale; no permission is inferred.
    Unavailable,
}
impl From<Result<ui::ServerCapabilities, sdk::permissions::PermissionDataError>>
    for FfiServerCapabilitiesState
{
    fn from(value: Result<ui::ServerCapabilities, sdk::permissions::PermissionDataError>) -> Self {
        match value {
            Ok(value) => Self::Available {
                value: value.into(),
            },
            Err(_) => Self::Unavailable,
        }
    }
}

/// One coherent channel/global capability image.
#[derive(Clone, uniffi::Record)]
pub struct FfiCapabilityView {
    /// Connection epoch that produced these facts.
    pub generation: u64,
    /// Available global permissions or explicitly unavailable evidence.
    pub global: FfiGlobalPermissionsState,
    /// Available channel affordances or explicitly unavailable evidence.
    pub channel: FfiChannelCapabilitiesState,
}
impl From<ui::CapabilityView> for FfiCapabilityView {
    fn from(value: ui::CapabilityView) -> Self {
        Self {
            generation: value.generation.get(),
            global: value.global.into(),
            channel: value.channel.into(),
        }
    }
}
/// One coherent account/global server capability image.
#[derive(Clone, uniffi::Record)]
pub struct FfiAccountCapabilityView {
    /// Connection epoch that produced these facts.
    pub generation: u64,
    /// Available global permissions or explicitly unavailable evidence.
    pub global: FfiGlobalPermissionsState,
    /// Available server affordances or explicitly unavailable evidence.
    pub server: FfiServerCapabilitiesState,
}
impl From<ui::AccountCapabilityView> for FfiAccountCapabilityView {
    fn from(value: ui::AccountCapabilityView) -> Self {
        Self {
            generation: value.generation.get(),
            global: value.global.into(),
            server: value.server.into(),
        }
    }
}

/// One channel's atomic shared capability baseline and changes.
#[derive(uniffi::Object)]
pub struct FfiCapabilitySubscription {
    initial: FfiCapabilityView,
    stream: PullStream<ui::CapabilityView>,
}
#[uniffi::export]
impl FfiCapabilitySubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiCapabilityView {
        self.initial.clone()
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiCapabilityView>, FfiError> {
        Ok(self.stream.next().await?.map(Into::into))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}

/// One account's atomic shared server-capability baseline and changes.
#[derive(uniffi::Object)]
pub struct FfiAccountCapabilitySubscription {
    initial: FfiAccountCapabilityView,
    stream: PullStream<ui::AccountCapabilityView>,
}
#[uniffi::export]
impl FfiAccountCapabilitySubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiAccountCapabilityView {
        self.initial.clone()
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiAccountCapabilityView>, FfiError> {
        Ok(self.stream.next().await?.map(Into::into))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}

#[uniffi::export]
impl FfiSession {
    /// Observes fresh shared global and channel affordances for one exact channel.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the channel identifier is not a UUID.
    pub fn observe_capabilities(
        &self,
        channel_id: &str,
    ) -> Result<Arc<FfiCapabilitySubscription>, FfiError> {
        let value =
            ui::CapabilityService::new(self.inner.clone()).subscribe(parse_uuid(channel_id)?);
        Ok(Arc::new(FfiCapabilitySubscription {
            initial: value.snapshot.into(),
            stream: PullStream::new(value.stream),
        }))
    }
    /// Observes fresh shared global and server affordances for this account.
    #[must_use]
    pub fn observe_account_capabilities(&self) -> Arc<FfiAccountCapabilitySubscription> {
        let value = ui::CapabilityService::new(self.inner.clone()).subscribe_account();
        Arc::new(FfiAccountCapabilitySubscription {
            initial: value.snapshot.into(),
            stream: PullStream::new(value.stream),
        })
    }
}
