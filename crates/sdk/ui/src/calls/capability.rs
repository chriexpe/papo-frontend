//! Whether this account may join each voice channel, from the admitted resources: the one
//! evaluation behind both the live `CallView` map and `CallService::connect_voice`.

use papo_sdk::{
    ChannelKind, ResourceSnapshot, Uuid,
    permissions::{VoiceAccess, voice_access},
};
use std::collections::BTreeMap;

/// Projected voice-connect capability for one channel, independent of `read_channel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum VoiceCapability {
    /// Admitted evidence confirms a voice channel with `connect_voice` while online.
    Allowed,
    /// Admitted evidence confirms `connect_voice` is denied or the channel was deleted.
    Denied,
    /// Target channel is not a voice channel.
    NotVoiceChannel,
    /// Offline, pre-reconcile, or missing/uncertain permission evidence.
    Unknown,
}

/// `channel`'s capability for `user` in `resources`, which the caller has checked are the
/// online generation's.
pub(super) fn capability(
    resources: &ResourceSnapshot,
    user: Uuid,
    channel: Uuid,
) -> VoiceCapability {
    match voice_access(resources, user, channel) {
        VoiceAccess::Allowed => VoiceCapability::Allowed,
        VoiceAccess::Denied => VoiceCapability::Denied,
        VoiceAccess::NotVoiceChannel => VoiceCapability::NotVoiceChannel,
        VoiceAccess::Unknown | _ => VoiceCapability::Unknown,
    }
}

/// The capability of every voice channel in `resources`.
pub(super) fn voice_channels(
    resources: &ResourceSnapshot,
    user: Uuid,
) -> BTreeMap<Uuid, VoiceCapability> {
    resources
        .channels
        .iter()
        .filter(|channel| channel.kind == ChannelKind::Voice)
        .map(|channel| (channel.id, capability(resources, user, channel.id)))
        .collect()
}
