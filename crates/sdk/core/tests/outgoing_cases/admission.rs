//! Settling an uncertain admission by its local identity at the public SDK: a refusal before
//! commit, a duplicate identity and a send whose caller stopped waiting.

use super::*;
use papo_sdk::{AdmissionFailure, AdmissionOutcome};
use std::future::Future;
use std::task::Poll;

fn message(text: &str) -> OutgoingMessage {
    OutgoingMessage {
        content: text.into(),
        ..Default::default()
    }
}

fn draft(text: &str) -> DraftBody {
    DraftBody {
        message: message(text),
        ..Default::default()
    }
}

#[test]
fn a_refusal_before_commit_settles_as_not_admitted_and_a_reused_identity_as_admitted() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let composer = queue.composer(channel);
        // A reply to a local operation that never existed fails inside the transaction: the
        // error alone does not say whether this identity entered the outbox.
        let orphan = OutgoingMessage {
            reply_to: Some(MessageTarget::Local(id(99))),
            ..message("reply to nothing")
        };
        let refused = composer
            .send(1, id(1), orphan, UnixMicros(1))
            .await
            .expect_err("a missing dependency is refused");
        assert_eq!(refused.admission_failure(), AdmissionFailure::Reconcile);
        assert_eq!(
            queue.reconcile_admission(id(1)).await?,
            AdmissionOutcome::NotAdmitted
        );

        composer
            .send(2, id(2), message("admitted"), UnixMicros(2))
            .await?;
        let duplicate = composer
            .send(3, id(2), message("same identity"), UnixMicros(3))
            .await
            .expect_err("an identity is admitted once");
        assert!(matches!(duplicate, OutgoingError::AlreadyExists));
        assert_eq!(duplicate.admission_failure(), AdmissionFailure::Reconcile);
        assert_eq!(
            queue.reconcile_admission(id(2)).await?,
            AdmissionOutcome::Admitted
        );
        // Still admitted once it is sent: the outbox keeps the row.
        state(&session, id(2), OperationState::Sent).await?;
        assert_eq!(
            queue.reconcile_admission(id(2)).await?,
            AdmissionOutcome::Admitted
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_send_whose_caller_stopped_waiting_settles_as_admitted() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let composer = queue.composer(channel);
        composer.save(1, draft("typed"), UnixMicros(1)).await?;
        // One poll hands the send to the SDK runtime; dropping it stops only the waiting.
        let mut send = Box::pin(composer.send(2, id(1), message("typed"), UnixMicros(2)));
        std::future::poll_fn(|cx| {
            let _ = send.as_mut().poll(cx);
            Poll::Ready(())
        })
        .await;
        drop(send);
        // Settling waits for the abandoned attempt instead of reading before its commit.
        assert_eq!(
            queue.reconcile_admission(id(1)).await?,
            AdmissionOutcome::Admitted
        );
        let cleared = composer.load().await?.ok_or("tombstone missing")?;
        assert_eq!(
            cleared.body.message.content, "",
            "the transfer cleared the draft"
        );
        assert_eq!(
            queue.reconcile_admission(id(3)).await?,
            AdmissionOutcome::NotAdmitted,
            "an identity never submitted"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn settling_after_the_session_closed_proves_nothing() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        queue
            .composer(channel)
            .send(1, id(1), message("sent"), UnixMicros(1))
            .await?;
        f.client()
            .handle()
            .remove_account(session.account())
            .await?;
        assert!(matches!(
            queue.reconcile_admission(id(1)).await,
            Err(OutgoingError::Session(_))
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
