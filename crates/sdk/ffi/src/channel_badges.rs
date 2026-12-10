//! Per-conversation badge evidence of one session, for lists the channel projection does not
//! cover (direct conversations). Counting and evidence stay in the SDK's badge owner.

use std::sync::Arc;

use papo_sdk_ui::sdk;

use crate::{error::FfiError, reading::FfiChannelBadges, session::FfiSession};

/// One conversation's badge, keyed by its backend channel identity.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelBadgeEntry {
    /// Backend channel or direct-conversation identity.
    pub channel_id: String,
    /// Unread and mention evidence, with unknown parts preserved.
    pub badges: FfiChannelBadges,
}

/// One coalesced badge image of the session's admitted conversations.
#[derive(Clone, uniffi::Record)]
pub struct FfiConversationBadges {
    /// Session epoch that admitted these inputs.
    pub generation: u64,
    /// Publication sequence; zero is the not-yet-evaluated initial image, which claims nothing.
    pub version: u64,
    /// Both the channel and the direct-conversation lists were complete for this generation.
    pub complete: bool,
    /// Every known non-denied conversation, channels and direct conversations alike.
    pub conversations: Vec<FfiChannelBadgeEntry>,
}

impl From<&sdk::BadgesSnapshot> for FfiConversationBadges {
    fn from(value: &sdk::BadgesSnapshot) -> Self {
        Self {
            generation: value.generation.get(),
            version: value.version,
            complete: value.channels_complete,
            conversations: value
                .channels
                .iter()
                .map(|(id, badges)| FfiChannelBadgeEntry {
                    channel_id: id.to_string(),
                    badges: badges.as_ref().into(),
                })
                .collect(),
        }
    }
}

/// Initial badge image followed by coalesced changes; ends when the session closes.
#[derive(uniffi::Object)]
pub struct FfiConversationBadgeSubscription {
    updates: crate::subscription::Watch<Arc<sdk::BadgesSnapshot>>,
}

#[uniffi::export]
impl FfiConversationBadgeSubscription {
    /// Returns the current image once, then each change.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiConversationBadges>, FfiError> {
        Ok(self
            .updates
            .next()
            .await?
            .map(|value| value.as_ref().into()))
    }

    /// Cancels native observation immediately.
    pub fn cancel(&self) {
        self.updates.close();
    }
}

#[uniffi::export]
impl FfiSession {
    /// Observes the badge evidence of every conversation of this account, as desktop reads it for
    /// direct conversations. Server channels also carry theirs in `observe_channels`.
    #[must_use]
    pub fn observe_conversation_badges(&self) -> Arc<FfiConversationBadgeSubscription> {
        Arc::new(FfiConversationBadgeSubscription {
            updates: crate::subscription::Watch::new(self.inner.subscribe_badges()),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, sync::Arc};

    use papo_sdk_ui::sdk::{self, Generation, UnreadCount, Uuid};

    use super::FfiConversationBadges;
    use crate::reading::FfiUnreadCount;

    #[test]
    fn direct_conversation_badges_keep_unknown_unread_and_lower_bounds() {
        let channel = Uuid::from_u128(7);
        let snapshot = sdk::BadgesSnapshot {
            generation: Generation::for_test(3),
            version: 2,
            channels_complete: false,
            channels: BTreeMap::from([(
                channel,
                Arc::new(sdk::ChannelBadges {
                    has_unread: None,
                    mention_count: UnreadCount::AtLeast(4),
                    direct_message: true,
                }),
            )]),
        };
        let image = FfiConversationBadges::from(&snapshot);
        assert_eq!(
            (image.generation, image.version, image.complete),
            (3, 2, false)
        );
        let [entry] = image.conversations.as_slice() else {
            panic!("one conversation");
        };
        assert_eq!(entry.channel_id, channel.to_string());
        assert_eq!(entry.badges.has_unread, None);
        assert!(entry.badges.direct_message);
        assert!(matches!(
            entry.badges.mention_count,
            FfiUnreadCount::AtLeast { count: 4 }
        ));
    }
}
