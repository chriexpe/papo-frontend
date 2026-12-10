//! Native handoffs retain per-row source admission failures and their original account incarnation.

use super::*;
use crate::{
    notification_error::FfiNotificationError,
    test_support::{Harness, TestResult},
};

fn delivery(session: &sdk::Session, channel: sdk::Uuid) -> sdk::NotificationDelivery {
    sdk::NotificationDelivery {
        target: sdk::NotificationTarget {
            account: session.account(),
            generation: session.generation(),
            channel,
            message: sdk::Uuid::from_u128(25),
        },
        sender: sdk::NotificationSender::default(),
        at: None,
        direct: false,
        preview: None,
        sound: false,
    }
}

#[test]
fn failed_source_admission_does_not_discard_other_handoffs() -> TestResult {
    let harness = Harness::open(sdk::ClientConfig::default())?;
    let session = harness.login("notify-sources")?;
    let channel = harness.channel(&session)?.parse()?;
    let valid = delivery(&session.inner, channel);
    let mut stale = valid.clone();
    stale.target.generation = sdk::Generation::for_test(u64::MAX);
    let report = FfiBackgroundReport::from_sdk(
        sdk::BackgroundReport {
            accounts: vec![sdk::BackgroundAccountResult {
                account: session.inner.account(),
                outcome: sdk::BackgroundOutcome::Complete,
            }],
            deliveries: vec![stale, valid],
        },
        &harness.client.handle,
    );
    assert_eq!(report.deliveries.len(), 2);
    assert!(report.deliveries[0].source().is_err());
    let source = report.deliveries[1].source()?;
    source.validate_target(&report.deliveries[1].snapshot().target)?;
    source.release();
    assert!(matches!(
        report.accounts[0].outcome,
        FfiBackgroundOutcome::Complete
    ));
    Ok(())
}

#[test]
fn captured_handoff_source_never_reopens_a_replacement_login() -> TestResult {
    let harness = Harness::open(sdk::ClientConfig::default())?;
    let session = harness.login("notify-source")?;
    let channel = harness.channel(&session)?.parse()?;
    let report = FfiBackgroundReport::from_sdk(
        sdk::BackgroundReport {
            accounts: vec![],
            deliveries: vec![delivery(&session.inner, channel)],
        },
        &harness.client.handle,
    );
    let before = report.deliveries[0].source()?;
    before.release();
    harness.run(async {
        session.auth().logout().await?;
        let replacement = harness
            .client
            .auth(&harness.server_id.to_string())?
            .login("notify-source".into(), "Aabcdefghijklmnop!".into(), 0)
            .await?;
        assert!(!replacement.is_closed());
        assert!(matches!(
            report.deliveries[0].source(),
            Err(FfiNotificationError::Session {
                reason: FfiError::Closed
            })
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}
