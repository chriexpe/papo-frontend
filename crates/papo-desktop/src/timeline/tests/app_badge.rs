//! The APP badge after a bridged author's or an app's name, never after a person's.

use std::sync::Arc;

use imbl::Vector;
use papo_sdk::{ExternalAuthor, Message, Uuid};
use papo_sdk_ui::TimelineItem;
use papo_sdk_ui::message_content::MessageContent;

use super::{find_part, message, runtime};
use crate::design::MessageLayout;

/// Message `n` bridged from elsewhere, by `name`.
fn bridged(n: u128, name: &str) -> Arc<TimelineItem> {
    let id = Uuid::from_u128(n);
    Arc::new(TimelineItem::Message {
        reply: None,
        pending: None,
        id,
        message: Arc::new(Message {
            id: Some(id.to_string()),
            content: Some("from the other side".to_owned()),
            created_at: Some("2026-11-20T14:05:00Z".to_owned()),
            external_author: Some(ExternalAuthor {
                source: Some("wormhole".to_owned()),
                id: Some("42".to_owned()),
                name: Some(name.to_owned()),
                ..ExternalAuthor::default()
            }),
            ..Message::default()
        }),
        content: Arc::new(MessageContent::parse("from the other side")),
    })
}

#[test]
fn a_bridged_author_wears_the_app_badge_and_a_person_does_not() {
    let items: Vector<_> = [message(1, "ana", 60, "hello"), bridged(2, "Wormy")]
        .into_iter()
        .collect();
    let rt = runtime(items, MessageLayout::default());
    assert!(find_part(&rt, 2, "app-badge").is_some(), "after Wormy");
    assert!(
        find_part(&rt, 1, "app-badge").is_none(),
        "never after a person"
    );
}
