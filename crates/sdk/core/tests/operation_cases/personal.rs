//! Public personal operations prove acknowledgement ordering, account isolation and generation cancellation.

use papo_api::wire::{
    Notifications, UpdateAvatarRequest, UpdateChannelUserSettingRequest, UpdateUserRequest,
    UpdateUserSettingsRequest, UserConfig,
};
use papo_sdk::{
    ClientError,
    operations::{
        OperationError, RefreshStatus, profile::ProfileChange, settings::NotificationSwitch,
    },
};

use super::{Fixture, Result, setup};
use serde_json::json;

#[test]
fn acknowledged_profile_refresh_retains_metadata_without_inline_avatar_bytes() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (first, second, _) = setup(&f).await?;
        let receipt = first
            .operations()
            .update_profile(UpdateUserRequest {
                nickname: "changed".into(),
                status: "busy working".into(),
                description: "profile description".into(),
                typing: Some("typing phrase".into()),
            })
            .await?;
        assert_eq!(receipt.refresh, RefreshStatus::Updated);
        receipt.validate(&first)?;
        assert!(receipt.validate(&second).is_err());
        let resources = first.subscribe_resources().borrow().clone();
        let user = first.account().user();
        assert_eq!(
            resources
                .users
                .get(user)
                .and_then(|summary| summary.nickname.as_deref()),
            Some("changed")
        );
        assert_eq!(
            resources
                .profiles
                .get(user)
                .and_then(|profile| profile.description.as_deref()),
            Some("profile description")
        );
        let receipt = first
            .operations()
            .update_avatar(UpdateAvatarRequest {
                avatar: "fixture-inline-bytes".into(),
                avatar_format: "png".into(),
            })
            .await?;
        assert_eq!(receipt.refresh, RefreshStatus::Updated);
        let resources = first.subscribe_resources().borrow().clone();
        let profile = resources.profiles.get(user).ok_or("missing profile")?;
        assert_eq!(profile.avatar_format.as_deref(), Some("png"));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_change_of_one_profile_field_keeps_the_others_the_server_holds() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (first, _, _) = setup(&f).await?;
        let user = first.account().user();
        first
            .operations()
            .update_profile(UpdateUserRequest {
                nickname: "Lia".into(),
                status: "on call".into(),
                description: "about me".into(),
                typing: Some("is writing…".into()),
            })
            .await?;
        let receipt = first
            .operations()
            .change_profile(ProfileChange {
                nickname: Some("Lia M.".into()),
                ..ProfileChange::default()
            })
            .await?;
        assert_eq!(receipt.refresh, RefreshStatus::Updated);
        let resources = first.subscribe_resources().borrow().clone();
        let own = resources.users.get(user).ok_or("missing user")?;
        assert_eq!(own.nickname.as_deref(), Some("Lia M."));
        assert_eq!(own.status_message.as_deref(), Some("on call"), "kept");
        assert_eq!(own.typing.as_deref(), Some("is writing…"), "kept");
        let profile = resources.profiles.get(user).ok_or("missing profile")?;
        assert_eq!(profile.description.as_deref(), Some("about me"), "kept");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn two_profile_changes_at_once_both_land() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (first, _, _) = setup(&f).await?;
        let user = first.account().user();
        first
            .operations()
            .update_profile(UpdateUserRequest {
                nickname: "Lia".into(),
                status: "on call".into(),
                ..Default::default()
            })
            .await?;
        let operations = first.operations();
        let (nickname, status) = tokio::join!(
            operations.change_profile(ProfileChange {
                nickname: Some("Lia M.".into()),
                ..ProfileChange::default()
            }),
            operations.change_profile(ProfileChange {
                status_message: Some("away for lunch".into()),
                ..ProfileChange::default()
            }),
        );
        nickname?;
        status?;
        let resources = first.subscribe_resources().borrow().clone();
        let own = resources.users.get(user).ok_or("missing user")?;
        assert_eq!(own.nickname.as_deref(), Some("Lia M."));
        assert_eq!(own.status_message.as_deref(), Some("away for lunch"));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn rejected_profile_mutation_preserves_last_confirmed_projection() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (first, _, _) = setup(&f).await?;
        let user = first.account().user();
        first
            .operations()
            .update_profile(UpdateUserRequest {
                nickname: "confirmed".into(),
                ..Default::default()
            })
            .await?;
        f.server()
            .fail_next_rest("PUT", &format!("/users/{user}"), 403)
            .await?;
        let result = first
            .operations()
            .update_profile(UpdateUserRequest {
                nickname: "denied".into(),
                ..Default::default()
            })
            .await;
        assert!(matches!(
            result,
            Err(OperationError::Session(ClientError::Api(
                papo_api::Error::Problem { status: 403, .. }
            )))
        ));
        let resources = first.subscribe_resources().borrow().clone();
        assert!(resources.profiles.get(user).is_some());
        assert_eq!(
            resources
                .users
                .get(user)
                .and_then(|summary| summary.nickname.as_deref()),
            Some("confirmed")
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn account_and_channel_settings_refresh_without_changing_another_account() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (first, second, channel) = setup(&f).await?;
        let receipt = first
            .operations()
            .update_user_settings(UpdateUserSettingsRequest {
                config: UserConfig {
                    notifications: Some(Notifications {
                        enabled: Some(false),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            })
            .await?;
        assert_eq!(receipt.account, first.account());
        assert_eq!(
            receipt
                .value
                .config
                .and_then(|c| c.notifications)
                .and_then(|n| n.enabled),
            Some(false)
        );
        assert_eq!(receipt.refresh, RefreshStatus::Updated);
        let before = second.subscribe_resources().borrow().clone();
        let receipt = first
            .operations()
            .update_channel_settings(
                channel,
                UpdateChannelUserSettingRequest {
                    notification_settings: "off".into(),
                },
            )
            .await?;
        assert_eq!(receipt.refresh, RefreshStatus::Updated);
        assert_eq!(
            receipt.value.user_id.as_deref(),
            Some(first.account().user().to_string().as_str())
        );
        let resources = first.subscribe_resources().borrow().clone();
        assert_eq!(
            resources
                .channels
                .get(channel)
                .and_then(|c| c.notification_settings.as_ref()),
            Some(&papo_sdk::BackendMode::Off)
        );
        assert_eq!(
            second.subscribe_resources().borrow().version,
            before.version
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn one_notification_switch_keeps_the_rest_of_the_saved_config_and_confirms_it() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (first, second, _) = setup(&f).await?;
        let notifications = first.notifications();
        let before = notifications.account_notifications();
        assert_eq!(before.map(|switches| switches.message_preview), Some(true));
        let receipt = first
            .operations()
            .change_notification_switch(NotificationSwitch::MessagePreview(false))
            .await?;
        assert_eq!(receipt.refresh, RefreshStatus::Updated);
        let saved = receipt.value.config.ok_or("no config saved")?;
        let switches = saved.notifications.ok_or("no notifications saved")?;
        assert_eq!(switches.message_preview, Some(false));
        assert_eq!(switches.enabled, Some(true));
        assert_eq!(switches.sound, Some(true));
        assert_eq!(saved.theme.as_deref(), Some("system"));
        let display = saved.display.ok_or("no display saved")?;
        assert_eq!(display.message_density.as_deref(), Some("normal"));
        assert_eq!(display.show_avatars, Some(true));
        let confirmed = notifications
            .account_notifications()
            .ok_or("not confirmed")?;
        assert!(!confirmed.message_preview);
        assert!(confirmed.enabled && confirmed.mentions && confirmed.sound);
        // A second change merges over the first one's save.
        first
            .operations()
            .change_notification_switch(NotificationSwitch::Sound(false))
            .await?;
        let confirmed = notifications
            .account_notifications()
            .ok_or("not confirmed")?;
        assert!(!confirmed.message_preview && !confirmed.sound);
        assert_eq!(
            second
                .notifications()
                .account_notifications()
                .map(|switches| switches.message_preview),
            Some(true)
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn direct_conversation_and_block_actions_refresh_only_the_requesting_account() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (first, second, _) = setup(&f).await?;
        let receipt = first
            .operations()
            .open_direct_conversation(second.account().user())
            .await?;
        let id = receipt.value.id.parse()?;
        assert_eq!(receipt.refresh, RefreshStatus::Updated);
        assert_eq!(first.subscribe_resources().borrow().dms.len(), 1);
        assert!(second.subscribe_resources().borrow().dms.is_empty());
        assert_eq!(
            first
                .operations()
                .direct_conversation(id)
                .await?
                .value
                .user
                .id
                .as_deref(),
            Some(second.account().user().to_string().as_str())
        );
        first
            .operations()
            .block_user(second.account().user())
            .await?;
        assert_eq!(
            first.operations().blocked_users().await?.value.users.len(),
            1
        );
        first
            .operations()
            .unblock_user(second.account().user())
            .await?;
        assert!(first.subscribe_resources().borrow().blocks.is_empty());
        first.operations().close_direct_conversation(id).await?;
        assert!(first.subscribe_resources().borrow().dms.is_empty());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn reconnect_cancels_a_held_personal_read_without_publishing_its_old_generation() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (first, _, _) = setup(&f).await?;
        let generation = first.generation();
        let mut hold = f.server().hold_next_rest("GET", "/dms").await?;
        let operations = first.operations();
        let pending = tokio::spawn(async move { operations.direct_conversations().await });
        hold.wait_started().await?;
        first.reconnect()?;
        let result = pending.await?;
        assert!(matches!(
            result,
            Err(OperationError::Session(ClientError::Superseded))
        ));
        assert_ne!(first.generation(), generation);
        hold.release();
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn accepted_dm_setting_does_not_claim_unavailable_backend_policy_readback() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (first, second, _) = setup(&f).await?;
        let conversation = first
            .operations()
            .open_direct_conversation(second.account().user())
            .await?;
        let channel = conversation.value.id.parse()?;
        let receipt = first
            .operations()
            .update_channel_settings(
                channel,
                UpdateChannelUserSettingRequest {
                    notification_settings: "off".into(),
                },
            )
            .await?;
        assert_eq!(
            receipt.refresh,
            RefreshStatus::Warning(papo_sdk::RefreshFault::Unavailable)
        );
        assert_eq!(receipt.value.notification_settings.as_deref(), Some("off"));
        receipt.validate(&first)?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
#[test]
fn security_acknowledgments_remain_known_after_the_generation_changes() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (session, _, _) = setup(&f).await?;
        for password in [true, false] {
            crate::fixture::online(&session).await?;
            let generation = session.generation();
            let (method, path) = security_route(&session, password);
            f.server()
                .queue_operation_response(method, &path, 200, json!({}))
                .await?;
            let receipt = security_request(session.operations(), password).await?;
            assert_eq!(receipt.account, session.account());
            assert_eq!(receipt.generation, generation);
            assert_eq!(receipt.refresh, RefreshStatus::NotRequired);
            session.reconnect()?;
            assert!(matches!(
                receipt.validate(&session),
                Err(OperationError::Session(ClientError::Superseded))
            ));
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn dispatched_security_changes_are_unknown_and_never_replayed_after_reconnect() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (session, _, _) = setup(&f).await?;
        for password in [true, false] {
            crate::fixture::online(&session).await?;
            let (method, path) = security_route(&session, password);
            f.server()
                .queue_operation_response(method, &path, 200, json!({}))
                .await?;
            let mut held = f.server().hold_next_rest(method, &path).await?;
            let task = tokio::spawn(security_request(session.operations(), password));
            held.wait_started().await?;
            session.reconnect()?;
            assert!(matches!(task.await?, Err(OperationError::Unknown(_))));
            held.release();
            let requests = f.server().take_operation_requests().await;
            assert_eq!(
                requests
                    .iter()
                    .filter(|(m, p, _, _)| m == method && p == &path)
                    .count(),
                1
            );
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

fn security_route(session: &papo_sdk::Session, password: bool) -> (&'static str, String) {
    if password {
        (
            "PUT",
            format!("/users/{}/password", session.account().user()),
        )
    } else {
        ("POST", "/auth/drop_connection".into())
    }
}

async fn security_request(
    operations: papo_sdk::Operations,
    password: bool,
) -> std::result::Result<papo_sdk::OperationReceipt<()>, OperationError> {
    let (account, generation, refresh) = if password {
        let receipt = operations
            .change_password("synthetic-password".into())
            .await?;
        (receipt.account, receipt.generation, receipt.refresh)
    } else {
        let receipt = operations
            .revoke_connection("synthetic-connection".into())
            .await?;
        (receipt.account, receipt.generation, receipt.refresh)
    };
    Ok(papo_sdk::OperationReceipt {
        account,
        generation,
        refresh,
        value: (),
    })
}
