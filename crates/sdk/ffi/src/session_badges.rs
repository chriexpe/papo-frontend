//! Exact-session conversation badge observations; eligibility and coverage stay in the SDK.

use std::sync::Arc;

use papo_sdk_ui::sdk;

use crate::{
    error::FfiError, identity::FfiAccountId, reading::FfiChannelBadges, session::FfiSession,
    subscription::Watch,
};

/// Shared unread and eligible-trigger evidence for one admitted conversation.
#[derive(Clone, uniffi::Record)]
pub struct FfiConversationBadgeEntry {
    /// Backend channel identity within the exact account owning this observation.
    pub channel_id: String,
    /// SDK-selected badge facts, including unknown and lower-bound evidence.
    pub badges: FfiChannelBadges,
}

/// One coalesced account-owned badge publication, without fetching message or inbox rows.
#[derive(Clone, uniffi::Record)]
pub struct FfiSessionBadgeSnapshot {
    /// Original account identity; this observation never retargets a replacement session.
    pub account: FfiAccountId,
    /// Session epoch that admitted the badge inputs.
    pub generation: u64,
    /// SDK publication sequence; zero is the unevaluated initial image.
    pub version: u64,
    /// SDK availability predicate for this original session's current generation.
    pub available: bool,
    /// Whether the SDK has admitted both complete channel and direct-conversation lists.
    pub channels_complete: bool,
    /// Current per-conversation facts; denied conversations contribute no cached values.
    pub channels: Vec<FfiConversationBadgeEntry>,
}

impl FfiSessionBadgeSnapshot {
    fn from_sdk(
        account: sdk::AccountId,
        generation: sdk::Generation,
        value: &sdk::BadgesSnapshot,
    ) -> Self {
        Self {
            account: account.into(),
            generation: value.generation.get(),
            version: value.version,
            available: value.is_available_at(generation),
            channels_complete: value.channels_complete,
            channels: value
                .channels
                .iter()
                .map(|(id, badges)| FfiConversationBadgeEntry {
                    channel_id: id.to_string(),
                    badges: badges.as_ref().into(),
                })
                .collect(),
        }
    }
}

/// Initial and subsequent badge images bound to the original session capability.
#[derive(uniffi::Object)]
pub struct FfiSessionBadgeSubscription {
    session: sdk::Session,
    updates: Watch<Arc<sdk::BadgesSnapshot>>,
}

#[uniffi::export]
impl FfiSessionBadgeSubscription {
    /// Returns the atomic initial image once, then coalesced changes; source closure ends it.
    ///
    /// # Errors
    /// Returns `Busy` if another pull on this observer is already pending.
    pub async fn next(&self) -> Result<Option<FfiSessionBadgeSnapshot>, FfiError> {
        if self.session.is_closed() {
            self.updates.close();
            return Ok(None);
        }
        let next = self.updates.next().await?;
        if self.session.is_closed() {
            self.updates.close();
            return Ok(None);
        }
        Ok(next.map(|value| {
            FfiSessionBadgeSnapshot::from_sdk(
                self.session.account(),
                self.session.generation(),
                &value,
            )
        }))
    }

    /// Cancels this observer without changing shared reading or notification policy.
    pub fn cancel(&self) {
        self.updates.close();
    }
}

#[uniffi::export]
impl FfiSession {
    /// Observes existing per-conversation badges, including direct-message rows.
    ///
    /// # Errors
    /// Returns `Closed` when this original account incarnation has been revoked.
    pub fn observe_badges(&self) -> Result<Arc<FfiSessionBadgeSubscription>, FfiError> {
        self.ensure_open()?;
        Ok(Arc::new(FfiSessionBadgeSubscription {
            session: self.inner.clone(),
            updates: Watch::new(self.inner.subscribe_badges()),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::FfiUnreadCount;
    use std::collections::BTreeMap;

    fn image(version: u64, count: sdk::UnreadCount) -> sdk::BadgesSnapshot {
        sdk::BadgesSnapshot {
            generation: sdk::Generation::for_test(3),
            version,
            channels_complete: false,
            channels: BTreeMap::from([(
                sdk::Uuid::from_u128(5),
                Arc::new(sdk::ChannelBadges {
                    has_unread: None,
                    mention_count: count,
                    direct_message: true,
                }),
            )]),
        }
    }

    fn account() -> sdk::AccountId {
        sdk::AccountId::new(
            sdk::ServerId::parse("02020202020202020202020202020202")
                .expect("canonical fixture identity"),
            sdk::Uuid::from_u128(4),
        )
    }

    #[test]
    fn direct_badges_keep_unknown_and_lower_bound_evidence() {
        let value = FfiSessionBadgeSnapshot::from_sdk(
            account(),
            sdk::Generation::for_test(3),
            &image(1, sdk::UnreadCount::AtLeast(2)),
        );
        assert_eq!(value.account, account().into());
        assert!(value.available);
        assert!(!value.channels_complete);
        assert_eq!(
            value.channels[0].channel_id,
            sdk::Uuid::from_u128(5).to_string()
        );
        let badges = &value.channels[0].badges;
        assert_eq!(badges.has_unread, None);
        assert!(badges.direct_message);
        assert!(matches!(
            badges.mention_count,
            FfiUnreadCount::AtLeast { count: 2 }
        ));
    }

    #[test]
    fn exact_zero_remains_distinct_from_an_unknown_initial_image() {
        let source = image(0, sdk::UnreadCount::Exact(0));
        let value =
            FfiSessionBadgeSnapshot::from_sdk(account(), sdk::Generation::for_test(3), &source);
        assert!(!value.available);
        assert!(matches!(
            value.channels[0].badges.mention_count,
            FfiUnreadCount::Exact { count: 0 }
        ));
    }

    #[test]
    fn availability_uses_the_existing_sdk_generation_contract() {
        let source = image(1, sdk::UnreadCount::Exact(1));
        for (generation, expected) in [(2, false), (3, true), (4, true)] {
            let value = FfiSessionBadgeSnapshot::from_sdk(
                account(),
                sdk::Generation::for_test(generation),
                &source,
            );
            assert_eq!(value.available, expected);
            assert_eq!(value.generation, 3);
        }
    }

    #[test]
    fn cancellation_ends_only_the_foreign_observer() -> crate::test_support::TestResult {
        let harness = crate::test_support::Harness::open(sdk::ClientConfig::default())?;
        let session = harness.login("badge-observation")?;
        harness.run(async {
            let original = session.observe_badges()?;
            let initial = original.next().await?.ok_or("badge baseline")?;
            assert_eq!(initial.account, session.account());
            original.cancel();
            assert!(original.next().await?.is_none());
            let another = session.observe_badges()?;
            assert!(another.next().await?.is_some());
            another.cancel();
            assert!(!session.is_closed());
            Ok::<_, Box<dyn std::error::Error>>(())
        })??;
        Ok(())
    }

    #[test]
    fn a_badge_observer_never_follows_a_replacement_login() -> crate::test_support::TestResult {
        let harness = crate::test_support::Harness::open(sdk::ClientConfig::default())?;
        let session = harness.login("badge-replacement")?;
        harness.run(async {
            let original = session.observe_badges()?;
            assert!(original.next().await?.is_some());
            session.auth().logout().await?;
            let replacement = harness
                .client
                .auth(&harness.server_id.to_string())?
                .login("badge-replacement".into(), "Aabcdefghijklmnop!".into(), 0)
                .await?;
            assert!(original.next().await?.is_none());
            assert!(matches!(session.observe_badges(), Err(FfiError::Closed)));
            let current = replacement.observe_badges()?;
            assert_eq!(
                current.next().await?.ok_or("replacement baseline")?.account,
                replacement.account()
            );
            current.cancel();
            Ok::<_, Box<dyn std::error::Error>>(())
        })??;
        Ok(())
    }
}
