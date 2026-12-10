//! Notification boundary regression tests use real SDK sessions, storage and loopback restoration.

use crate::{
    error::FfiError,
    notification_error::FfiNotificationError,
    notification_records::FfiNotificationRecord,
    notification_settings::{FfiChannelNotificationMode, FfiChannelNotificationSetting},
    test_support::{Harness, TestResult},
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

#[test]
fn releasing_a_foreign_consumer_retires_parked_delivery_and_policy_watches() -> TestResult {
    let harness = Harness::open(sdk::ClientConfig::default())?;
    let session = harness.login("notify-retire")?;
    let notifications = session.notifications()?;
    let status = notifications.observe_status()?;
    let account = notifications.observe_account_settings()?;
    let device = notifications.observe_settings()?;
    harness.run(async {
        assert!(status.next().await?.is_some());
        assert!(account.next().await?.is_some());
        assert!(device.next().await?.is_some());
        let pending = notifications.next_delivery();
        futures_util::pin_mut!(pending);
        assert!(futures_util::poll!(pending.as_mut()).is_pending());
        assert!(matches!(
            notifications.next_delivery().await,
            Err(FfiNotificationError::Busy)
        ));
        notifications.release();
        assert!(status.next().await?.is_none());
        assert!(account.next().await?.is_none());
        assert!(device.next().await?.is_none());
        assert!(matches!(pending.await, Err(FfiNotificationError::Released)));
        // Releasing a wrapper does not close the shared account notification service.
        assert!(
            session
                .notifications()?
                .observe_status()?
                .next()
                .await?
                .is_some()
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn typed_deadlines_round_trip_and_duplicate_mutes_cannot_overwrite_the_committed_policy()
-> TestResult {
    use crate::notification_settings::{FfiChannelMute, FfiChannelMuteSetting};
    let harness = Harness::open(sdk::ClientConfig::default())?;
    let session = harness.login("notify-mute")?;
    let channel = harness.channel(&session)?;
    let service = session.notifications()?;
    harness.run(async {
        service
            .set_channel_mute(
                channel.clone(),
                Some(FfiChannelMute::Until {
                    expires_at_us: i64::MAX,
                }),
            )
            .await?;
        let before = service.settings().await?;
        assert_eq!(before.mutes.len(), 1);
        assert_eq!(before.mutes[0].channel_id, channel);
        assert!(matches!(
            before.mutes[0].mute,
            FfiChannelMute::Until {
                expires_at_us: i64::MAX
            }
        ));
        let mut invalid = before.clone();
        invalid.mutes.push(FfiChannelMuteSetting {
            channel_id: channel.clone(),
            mute: FfiChannelMute::Indefinite,
        });
        assert!(matches!(
            service.set_settings(invalid).await,
            Err(FfiNotificationError::InvalidData)
        ));
        assert!(matches!(
            service.settings().await?.mutes[0].mute,
            FfiChannelMute::Until {
                expires_at_us: i64::MAX
            }
        ));
        service.set_channel_mute(channel.clone(), None).await?;
        assert!(service.settings().await?.mutes.is_empty());
        service
            .set_channel_mute(
                channel.clone(),
                Some(FfiChannelMute::Until { expires_at_us: 0 }),
            )
            .await?;
        assert!(service.settings().await?.mutes.is_empty());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn old_notification_owner_cannot_retarget_a_new_login_of_the_same_account() -> TestResult {
    let harness = Harness::open(sdk::ClientConfig::default())?;
    let session = harness.login("notify-replace")?;
    let channel = harness.channel(&session)?;
    let notifications = session.notifications()?;
    let record = Arc::new(FfiNotificationRecord {
        inner: sdk::NotificationRecord {
            account: session.inner.account(),
            generation: session.inner.generation(),
            record: Arc::new(serde_json::from_value(serde_json::json!({
                "id": sdk::Uuid::from_u128(1).to_string(),
                "channel_id": channel,
                "message_id": sdk::Uuid::from_u128(2).to_string(),
            }))?),
            actual_mention: false,
        },
    });
    let target = notifications.target(&record)?;
    let original_copy = notifications.session_for_target(&target)?;
    notifications.inbox_presentation(&record)?;
    harness.run(async {
        session.auth().logout().await?;
        let replacement = harness
            .client
            .auth(&harness.server_id.to_string())?
            .login("notify-replace".into(), "Aabcdefghijklmnop!".into(), 0)
            .await?;
        assert!(session.is_closed());
        assert!(original_copy.is_closed());
        assert!(!replacement.is_closed());
        assert!(matches!(
            notifications.session_for_target(&target),
            Err(FfiNotificationError::Session {
                reason: FfiError::Closed
            })
        ));
        assert!(matches!(
            notifications.inbox_presentation(&record),
            Err(FfiNotificationError::Session {
                reason: FfiError::Closed
            })
        ));
        assert!(matches!(
            notifications.current_target(&target),
            Err(FfiNotificationError::Session {
                reason: FfiError::Closed
            })
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn duplicate_foreign_policy_keys_never_silently_overwrite_durable_settings() -> TestResult {
    let harness = Harness::open(sdk::ClientConfig::default())?;
    let session = harness.login("notify-settings")?;
    let channel = harness.channel(&session)?;
    let notifications = session.notifications()?;
    harness.run(async {
        let before = session.inner.notifications().settings().await?;
        let mut invalid = notifications.settings().await?;
        invalid.channels = vec![
            FfiChannelNotificationSetting {
                channel_id: channel.clone(),
                mode: FfiChannelNotificationMode::Off,
            },
            FfiChannelNotificationSetting {
                channel_id: channel.clone(),
                mode: FfiChannelNotificationMode::All,
            },
        ];
        assert!(matches!(
            notifications.set_settings(invalid).await,
            Err(FfiNotificationError::InvalidData)
        ));
        assert!(session.inner.notifications().settings().await? == before);
        let mut valid = notifications.settings().await?;
        valid.enabled = false;
        notifications.set_settings(valid).await?;
        assert!(!session.notifications()?.settings().await?.enabled);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}
