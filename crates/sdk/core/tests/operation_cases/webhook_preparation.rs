//! Scoped uploads accept native staging inputs, preserve typed preparation failures and create no queue item.

use super::*;
use papo_sdk::{
    OutgoingAttachment, OutgoingError, OutgoingMessage, StagingFailure,
    operations::webhooks::WebhookMessage,
};
use std::io::{self, Cursor, Read};

struct Unreadable;
impl Read for Unreadable {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "synthetic source refused",
        ))
    }
}

#[test]
fn webhook_pending_failure_remains_pre_dispatch_and_never_becomes_an_outgoing_item() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (session, _, _) = setup(&f).await?;
        let outgoing = session.outgoing();
        let before = outgoing.subscribe().await?.borrow().operations.len();
        let pending = outgoing.begin_staging(Unreadable)?;
        let result = session
            .operations()
            .execute_webhook(
                Uuid::from_u128(70),
                "synthetic-scoped-token".into(),
                WebhookMessage {
                    message: OutgoingMessage {
                        attachments: vec![OutgoingAttachment::from_pending("source.bin", pending)],
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .await;
        assert!(matches!(
            result,
            Err(OperationError::Staging(StagingFailure::Unreadable(
                io::ErrorKind::PermissionDenied
            )))
        ));
        assert_eq!(
            outgoing.subscribe().await?.borrow().operations.len(),
            before
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn webhook_never_retargets_another_accounts_staged_blob() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (source, other, _) = setup(&f).await?;
        let staged = source
            .outgoing()
            .stage_attachment(Cursor::new(b"private source".to_vec()))
            .await?;
        let result = other
            .operations()
            .execute_webhook(
                Uuid::from_u128(71),
                "synthetic-scoped-token".into(),
                WebhookMessage {
                    message: OutgoingMessage {
                        attachments: vec![OutgoingAttachment::from_staged("source.bin", staged)],
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .await;
        assert!(matches!(
            result,
            Err(OperationError::Attachment(OutgoingError::NotFound))
        ));
        assert!(
            other
                .outgoing()
                .subscribe()
                .await?
                .borrow()
                .operations
                .is_empty()
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
