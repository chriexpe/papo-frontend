//! Display callers use the same whole-config serialization and exact original read context.
use super::{Fixture, Result, setup};
use papo_sdk::operations::settings::{DisplayChange, NotificationSwitch};
use papo_sdk::{ClientError, OperationError, RefreshFault, RefreshStatus};
use serde_json::json;

#[test]
fn display_and_notification_changes_preserve_each_other_and_other_accounts() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (session, other, _) = setup(&f).await?;
        let operations = session.operations();
        let (display, notification) = tokio::join!(
            operations.change_display(DisplayChange::FontSize("huge".into())),
            operations.change_notification_switch(NotificationSwitch::Sound(false)),
        );
        display?.validate(&session)?;
        notification?.validate(&session)?;
        let read = operations.account_config().await?;
        assert_eq!(read.generation, session.generation());
        let config = read.value.ok_or("missing account config")?;
        assert_eq!(config.theme.as_deref(), Some("system"));
        let display = config.display.ok_or("missing display")?;
        assert_eq!(display.font_size.as_deref(), Some("huge"));
        assert_eq!(display.show_avatars, Some(true));
        let notifications = config.notifications.ok_or("missing notifications")?;
        assert_eq!(notifications.sound, Some(false));
        assert_eq!(notifications.message_preview, Some(true));
        assert_eq!(
            other
                .operations()
                .account_config()
                .await?
                .value
                .and_then(|config| config.display)
                .and_then(|display| display.font_size)
                .as_deref(),
            Some("medium")
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn display_change_refuses_incomplete_readback_without_writing_defaults() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (session, _, _) = setup(&f).await?;
        f.server().take_operation_requests().await;
        f.server()
            .queue_operation_response(
                "GET",
                "/auth/whoami",
                200,
                json!({
                    "id":session.account().user().to_string(),
                    "settings":{"config":{"theme":"system", "display":{"fontSize":"medium"}}}
                }),
            )
            .await?;
        assert!(matches!(
            session
                .operations()
                .change_display(DisplayChange::ShowAvatars(false))
                .await,
            Err(OperationError::InvalidData)
        ));
        assert!(
            f.server()
                .take_operation_requests()
                .await
                .iter()
                .all(|(method, path, _, _)| method != "PUT" || path != "/users/settings")
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn configuration_read_cannot_return_a_replaced_generations_values() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (session, _, _) = setup(&f).await?;
        let mut held = f.server().hold_next_rest("GET", "/auth/whoami").await?;
        let operations = session.operations();
        let read = tokio::spawn(async move { operations.account_config().await });
        held.wait_started().await?;
        session.reconnect()?;
        assert!(matches!(
            read.await?,
            Err(OperationError::Session(ClientError::Superseded))
        ));
        held.release();
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn acknowledged_display_change_keeps_its_receipt_when_policy_refresh_fails() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (session, _, _) = setup(&f).await?;
        let config = session.operations().account_config().await?.value;
        f.server()
            .queue_operation_response(
                "GET",
                "/auth/whoami",
                200,
                json!({"id":session.account().user().to_string(),"settings":{"config":config}}),
            )
            .await?;
        f.server()
            .queue_operation_response("GET", "/auth/whoami", 503, json!({}))
            .await?;
        let receipt = session
            .operations()
            .change_display(DisplayChange::ShowTimestamps(false))
            .await?;
        assert_eq!(
            receipt.refresh,
            RefreshStatus::Warning(RefreshFault::Request)
        );
        assert_eq!(
            receipt
                .value
                .config
                .and_then(|config| config.display)
                .and_then(|display| display.show_timestamps),
            Some(false)
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
