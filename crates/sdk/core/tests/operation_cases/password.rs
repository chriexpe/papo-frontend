//! The adopted desktop flow preserves its two-request order and never repeats an uncertain write.

use papo_sdk::{ChangePasswordRequest, OperationError, RefreshStatus};
use serde_json::json;

use super::{Fixture, Result, setup};

fn request() -> ChangePasswordRequest {
    ChangePasswordRequest {
        password: "Fixture-change-7!".into(),
    }
}

#[test]
fn password_change_validates_before_preparing_then_sends_once() -> Result {
    let fixture = Fixture::new(papo_test_server::Config::default())?;
    fixture.run(async {
        let (session, _, _) = setup(&fixture).await?;
        fixture.server().take_operation_requests().await;
        assert!(matches!(
            session
                .operations()
                .change_password(ChangePasswordRequest {
                    password: "short".into()
                })
                .await,
            Err(OperationError::InvalidInput)
        ));
        assert_eq!(fixture.server().take_operation_requests().await, Vec::new());
        let user = session.account().user();
        let reset = format!("/users/{user}/reset");
        let password = format!("/users/{user}/password");
        fixture
            .server()
            .queue_operation_response("POST", &reset, 200, json!({"response":"ok"}))
            .await?;
        fixture
            .server()
            .queue_operation_response("PUT", &password, 200, json!({"response":"ok"}))
            .await?;
        let receipt = session.operations().change_password(request()).await?;
        receipt.validate(&session)?;
        assert_eq!(receipt.refresh, RefreshStatus::NotRequired);
        let sent: Vec<_> = fixture
            .server()
            .take_operation_requests()
            .await
            .into_iter()
            .map(|(method, path, _, _)| (method, path))
            .collect();
        assert_eq!(
            sent,
            vec![("POST".to_owned(), reset), ("PUT".to_owned(), password)]
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn failed_reset_preparation_never_sends_the_password_change() -> Result {
    for status in [403, 503] {
        let fixture = Fixture::new(papo_test_server::Config::default())?;
        fixture.run(async {
            let (session, _, _) = setup(&fixture).await?;
            fixture.server().take_operation_requests().await;
            let reset = format!("/users/{}/reset", session.account().user());
            fixture
                .server()
                .queue_operation_response("POST", &reset, status, json!({}))
                .await?;
            let result = session.operations().change_password(request()).await;
            if status == 503 {
                assert!(matches!(result, Err(OperationError::Unknown(_))));
            } else {
                assert!(matches!(result, Err(OperationError::Session(_))));
            }
            let sent = fixture.server().take_operation_requests().await;
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].0, "POST");
            assert_eq!(sent[0].1, reset);
            Ok::<_, Box<dyn std::error::Error>>(())
        })??;
        fixture.finish()?;
    }
    Ok(())
}

#[test]
fn uncertain_password_write_never_repeats_preparation_or_change() -> Result {
    let fixture = Fixture::new(papo_test_server::Config::default())?;
    fixture.run(async {
        let (session, _, _) = setup(&fixture).await?;
        fixture.server().take_operation_requests().await;
        let user = session.account().user();
        let reset = format!("/users/{user}/reset");
        let password = format!("/users/{user}/password");
        fixture
            .server()
            .queue_operation_response("POST", &reset, 200, json!({"response":"ok"}))
            .await?;
        fixture
            .server()
            .queue_operation_response("PUT", &password, 503, json!({}))
            .await?;
        assert!(matches!(
            session.operations().change_password(request()).await,
            Err(OperationError::Unknown(_))
        ));
        let sent: Vec<_> = fixture
            .server()
            .take_operation_requests()
            .await
            .into_iter()
            .map(|(method, path, _, _)| (method, path))
            .collect();
        assert_eq!(
            sent,
            vec![("POST".to_owned(), reset), ("PUT".to_owned(), password)]
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
