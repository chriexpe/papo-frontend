//! Real account lifetime plus synthetic typed pages exercise foreign page ownership and folding.

use crate::test_support::{Harness, TestResult};
use sdk::operations::interactions::{MessageReactionGroup, MessageReactionUser, ReactorPage};

use super::*;

const CHANNEL: sdk::Uuid = sdk::Uuid::from_u128(80);
const MESSAGE: sdk::Uuid = sdk::Uuid::from_u128(81);

fn source(session: &FfiSession, message: sdk::Uuid, order: sdk::HistoryOrder) -> ReactorSource {
    ReactorSource {
        session: session.inner.clone(),
        generation: session.inner.generation(),
        channel: CHANNEL,
        message,
        order,
    }
}

fn page(user: sdk::Uuid, more: bool) -> ReactorPage {
    ReactorPage::for_test(
        vec![MessageReactionGroup {
            emoji_id: None,
            unicode: Some("👍".to_owned()),
            count: Some(1),
            users: Some(vec![MessageReactionUser {
                id: Some(user.to_string()),
                user_id: Some(user.to_string()),
                created_at: Some("2026-12-01T00:00:00Z".to_owned()),
            }]),
        }],
        more,
    )
}

fn message() -> Arc<FfiMessage> {
    FfiMessage::from_arc(Arc::new(sdk::Message {
        id: Some(MESSAGE.to_string()),
        channel_id: Some(CHANNEL.to_string()),
        ..sdk::Message::default()
    }))
}

#[test]
fn reactor_pages_preserve_source_chain_and_delegate_self_first_filtering() -> TestResult {
    let harness = Harness::open(sdk::ClientConfig::default())?;
    let session = harness.login("reactors")?;
    let other_session = harness.login("other_reactors")?;
    let reducer = session.open_reactors(
        &message(),
        vec![FfiReactionChip {
            emoji: FfiReactionEmoji::Unicode {
                glyph: "👍".to_owned(),
            },
            count: 3,
            mine: true,
            waiting: false,
            can_toggle: true,
        }],
    )?;
    let first_user = sdk::Uuid::from_u128(90);
    let first = Arc::new(FfiReactorPage::new(
        page(first_user, true),
        source(&session, MESSAGE, sdk::HistoryOrder::Asc),
        None,
    ));
    for wrong_source in [
        source(&other_session, MESSAGE, sdk::HistoryOrder::Asc),
        source(&session, sdk::Uuid::from_u128(82), sdk::HistoryOrder::Asc),
        source(&session, MESSAGE, sdk::HistoryOrder::Desc),
    ] {
        let wrong = Arc::new(FfiReactorPage::new(
            page(first_user, true),
            wrong_source,
            None,
        ));
        assert_eq!(reducer.push(&wrong), Err(FfiError::InvalidInput));
    }
    reducer.push(&first)?;
    assert_eq!(reducer.push(&first), Err(FfiError::InvalidInput));
    let initial = reducer.snapshot(None)?;
    assert!(initial.rows[0].you);
    assert_eq!(
        initial.rows[0].user_id,
        session.inner.account().user().to_string()
    );
    assert_eq!(initial.rows[1].user_id, first_user.to_string());
    assert!(initial.wants_more);
    assert!(!initial.exhausted);

    let second_user = sdk::Uuid::from_u128(91);
    let wrong_chain = Arc::new(FfiReactorPage::new(
        page(second_user, false),
        source(&session, MESSAGE, sdk::HistoryOrder::Asc),
        Some(sdk::operations::interactions::ReactorCursor::for_test(7)),
    ));
    assert_eq!(reducer.push(&wrong_chain), Err(FfiError::InvalidInput));
    let next = first.inner.next.clone().expect("continuation");
    let second = Arc::new(FfiReactorPage::new(
        page(second_user, false),
        source(&session, MESSAGE, sdk::HistoryOrder::Asc),
        Some(next),
    ));
    reducer.push(&second)?;
    let completed = reducer.snapshot(Some(FfiReactionEmoji::Unicode {
        glyph: "👍".to_owned(),
    }))?;
    assert_eq!(completed.rows.len(), 3);
    assert!(completed.rows[0].you);
    assert_eq!(completed.rows[2].user_id, second_user.to_string());
    assert!(completed.exhausted);
    assert!(!completed.wants_more);
    assert_eq!(reducer.push(&second), Err(FfiError::InvalidInput));

    harness.run(session.auth().logout())??;
    assert!(matches!(reducer.snapshot(None), Err(FfiError::Closed)));
    assert!(matches!(first.validate(), Err(FfiError::Closed)));
    Ok(())
}
