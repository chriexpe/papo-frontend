//! Controlled-clock mute durability, shared eligibility and expiry observation; no network or duration sleeps.

use super::{
    ChannelMute, NotificationSettings,
    deliver::{self, DeliveryOutcome},
    ledger,
    policy::{ChannelPolicy, Classification, PolicyResources, Provenance},
    tests::{candidate, fixture_with_config},
};
use crate::{ClientConfig, Session, UnixMicros, Uuid, WallClock, WallSleep};
use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::sync::watch;

const CHANNEL: Uuid = Uuid::from_u128(2);

struct Clock(watch::Sender<u64>);

impl Clock {
    fn at(micros: u64) -> Arc<Self> {
        Arc::new(Self(watch::channel(micros).0))
    }
    fn set(&self, micros: u64) {
        self.0.send_replace(micros);
    }
    fn config(self: &Arc<Self>) -> ClientConfig {
        ClientConfig {
            clock: self.clone(),
            ..ClientConfig::default()
        }
    }
}

impl WallClock for Clock {
    fn now(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_micros(*self.0.borrow())
    }
    fn sleep_until(&self, at: SystemTime) -> WallSleep<'_> {
        let mut changes = self.0.subscribe();
        Box::pin(async move {
            loop {
                let micros = *changes.borrow_and_update();
                if SystemTime::UNIX_EPOCH + Duration::from_micros(micros) >= at {
                    return;
                }
                if changes.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
        })
    }
}

#[test]
fn deadlines_use_the_same_before_at_after_predicate_for_badges_and_delivery() {
    let backend = papo_api::wire::Notifications::default();
    let mut settings = NotificationSettings::default();
    settings
        .muted
        .insert(CHANNEL, ChannelMute::Until { expires_at_us: 100 });
    for (micros, eligible) in [(99, false), (100, true), (101, true)] {
        let policy = ChannelPolicy::new(
            &settings,
            &backend,
            CHANNEL,
            false,
            Some(&crate::BackendMode::OnlyMentions),
            UnixMicros(micros),
        );
        assert_eq!(policy.delivery_eligible(true), Some(eligible));
        assert_eq!(
            policy.badge_eligible(Classification::KnownTrigger(Provenance::DirectMention)),
            Some(eligible)
        );
    }
    settings.muted.insert(CHANNEL, ChannelMute::Indefinite);
    assert!(settings.is_muted(CHANNEL, UnixMicros(i64::MAX)));
}

#[test]
fn historical_indefinite_sets_and_current_mixed_deadlines_round_trip() {
    let old = serde_json::json!({ "muted": [CHANNEL.to_string()] });
    let mut settings: NotificationSettings = serde_json::from_value(old).unwrap();
    assert_eq!(settings.muted[&CHANNEL], ChannelMute::Indefinite);
    settings.muted.insert(
        Uuid::from_u128(5),
        ChannelMute::Until { expires_at_us: 100 },
    );
    let restored: NotificationSettings =
        serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
    assert!(settings == restored);
    let defaults: NotificationSettings = serde_json::from_str("{}").unwrap();
    assert!(defaults.muted.is_empty());
}

mod delivery;
mod durability;
