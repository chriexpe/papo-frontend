//! Bounded source admission and cooperative account cancellation.
use crate::{
    attachments::FfiStagingOutcome,
    error::FfiError,
    staging_error::FfiStagingError,
    test_support::{Harness, TestResult},
};
use papo_sdk_ui::sdk;
use std::{io::Read, sync::Arc, task::Poll};

#[test]
fn only_explicit_source_finish_can_publish_a_complete_staged_file() -> TestResult {
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-source")?;
    h.run(async {
        let input = session.begin_attachment_input()?;
        let pending = input.pending();
        input.write(b"complete encoded bytes".to_vec()).await?;
        input.finish().await?;
        input.cancel(); // A spent producer cannot revoke the complete admitted source.
        drop(input);
        let staged = pending.wait().await?;
        assert_eq!(staged.size_bytes()?, 22);
        let reader = session.open_staged(Arc::clone(&staged)).await?;
        assert_eq!(reader.read(0, 64)?, b"complete encoded bytes");
        reader.release();
        assert!(matches!(
            reader.read(0, 1),
            Err(crate::outgoing_errors::FfiOutgoingError::Boundary {
                reason: FfiError::Closed
            })
        ));
        let unfinished = session.begin_attachment_input()?;
        let rejected = unfinished.pending();
        unfinished.write(b"truncated".to_vec()).await?;
        drop(unfinished);
        assert!(
            rejected.wait().await.is_err(),
            "abandoned source must not stage a truncated file"
        );
        assert!(matches!(
            rejected.outcome()?,
            Some(FfiStagingOutcome::Failed { .. })
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn weak_pending_wait_does_not_prevent_release_and_admitted_capture_keeps_its_pin() -> TestResult {
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-ownership")?;
    h.run(async {
        let input = session.begin_attachment_input()?;
        let pending = input.pending();
        let waiting = pending.wait();
        tokio::pin!(waiting);
        assert!(matches!(futures_util::poll!(&mut waiting), Poll::Pending));
        pending.release();
        assert!(matches!(
            waiting.await,
            Err(FfiStagingError::Boundary {
                reason: FfiError::Closed
            })
        ));
        input.cancel();
        drop(input);
        let input = session.begin_attachment_input()?;
        let pending = input.pending();
        input.write(b"owned".to_vec()).await?;
        input.finish().await?;
        let staged = pending.wait().await?;
        let admitted = staged.capture()?;
        staged.release();
        assert!(matches!(staged.capture(), Err(FfiError::Closed)));
        let mut file = session.inner.outgoing().open_staged(&admitted).await?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"owned");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn removing_an_account_interrupts_its_idle_provider_queue() -> TestResult {
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-remove")?;
    let input = session.begin_attachment_input()?;
    let pending = input.pending();
    h.run(async {
        // Input deliberately stays alive without finishing: native staging must observe its
        // SDK account stop instead of waiting for the producer or reporting successful EOF.
        h.client.remove_account(session.account()).await?;
        assert!(pending.wait().await.is_err());
        assert!(session.is_closed());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    input.cancel();
    Ok(())
}
