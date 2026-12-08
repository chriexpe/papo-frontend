//! Generated native capabilities retain their exact call and independent release completion.
use crate::{
    call_errors::{FfiCallError, FfiCallPhase},
    call_native::FfiVideoDestination,
    call_settings::default_call_settings,
    calls::FfiCall,
    test_support::{Harness, TestResult},
};
use papo_sdk_ui::sdk;
use std::{sync::Arc, task::Poll};
use uniffi::FfiConverterArc;

async fn joined(call: &FfiCall) -> TestResult {
    let observation = call.subscribe();
    while let Some(snapshot) = observation.next().await? {
        if matches!(
            snapshot.phase,
            FfiCallPhase::Joined | FfiCallPhase::Connected
        ) {
            observation.cancel();
            return Ok(());
        }
        if matches!(snapshot.phase, FfiCallPhase::Ended { .. }) {
            return Err("call ended before joined".into());
        }
    }
    Err("call observation ended".into())
}

#[test]
fn generated_native_call_handle_and_destination_keep_the_original_attempt() -> TestResult {
    let factory = Arc::new(sdk::FakeMediaFactory::new());
    let h = Harness::open(sdk::ClientConfig {
        media_engine: Some(factory),
        ..sdk::ClientConfig::default()
    })?;
    let session = h.login("ffi-call-owner")?;
    let channel = h.channel(&session)?;
    h.run(async {
        let first = session.join_call(&channel, default_call_settings())?;
        joined(&first).await?;
        let transferred = <FfiCall as FfiConverterArc<crate::UniFfiTag>>::lower(Arc::clone(&first));
        let native = <FfiCall as FfiConverterArc<crate::UniFfiTag>>::try_lift(transferred)?;
        assert!(
            Arc::ptr_eq(&native, &first),
            "JNI consumes the generated object, not a looked-up replacement"
        );
        let old_target = Arc::new(sdk::FakeVideoDestination::new(
            sdk::VideoDestinationId::from_raw(81),
        ));
        let (drained, receiver) = tokio::sync::watch::channel(false);
        let old =
            FfiVideoDestination::for_call(old_target.clone(), native.native_handle(), receiver);
        first.bind_local_preview(&old)?;
        let second = session.join_call(&channel, default_call_settings())?;
        joined(&second).await?;
        assert_ne!(first.attempt(), second.attempt());
        assert!(matches!(native.set_muted(false), Err(FfiCallError::Ended)));
        assert!(matches!(
            second.bind_local_preview(&old),
            Err(FfiCallError::Ended)
        ));
        let new_target = Arc::new(sdk::FakeVideoDestination::new(
            sdk::VideoDestinationId::from_raw(82),
        ));
        let (_new_drained, new_receiver) = tokio::sync::watch::channel(false);
        let new =
            FfiVideoDestination::for_call(new_target.clone(), second.native_handle(), new_receiver);
        second.bind_local_preview(&new)?;
        old.release();
        assert_eq!(second.snapshot().local_preview, Some(82));
        let release = old.wait_released();
        tokio::pin!(release);
        assert!(
            matches!(futures_util::poll!(&mut release), Poll::Pending),
            "revoke is not native drain"
        );
        drained.send_replace(true);
        release.await?;
        second.leave();
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn releasing_a_destination_rejects_rebinding_without_claiming_native_drain() -> TestResult {
    let h = Harness::open(sdk::ClientConfig {
        media_engine: Some(Arc::new(sdk::FakeMediaFactory::new())),
        ..sdk::ClientConfig::default()
    })?;
    let session = h.login("ffi-released-destination")?;
    let channel = h.channel(&session)?;
    h.run(async {
        let call = session.join_call(&channel, default_call_settings())?;
        joined(&call).await?;
        let target = Arc::new(sdk::FakeVideoDestination::new(
            sdk::VideoDestinationId::from_raw(91),
        ));
        let (completed, observer) = tokio::sync::watch::channel(false);
        let destination =
            FfiVideoDestination::for_call(target.clone(), call.native_handle(), observer);
        call.bind_local_preview(&destination)?;
        destination.release();
        destination.release();
        assert!(target.is_revoked());
        assert!(matches!(
            call.bind_local_preview(&destination),
            Err(FfiCallError::Closed)
        ));
        let release = destination.wait_released();
        tokio::pin!(release);
        assert!(
            matches!(futures_util::poll!(&mut release), Poll::Pending),
            "a closed foreign capability does not prove the native window was released"
        );
        completed.send_replace(true);
        release.await?;
        call.leave();
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}
