//! The APP badge after a bridged author's or an app's name, never after a person's, and the
//! room it takes kept on a continued row in inline Extra compact.

use std::sync::Arc;

use imbl::Vector;
use papo_sdk::{ExternalAuthor, Message, Uuid};
use papo_sdk_ui::TimelineItem;
use papo_sdk_ui::message_content::MessageContent;

use super::{find_part, message, runtime};
use crate::design::{Density, MessageLayout};

/// Message `n` bridged from elsewhere, by `name`, `seconds` after 14:00.
fn bridged(n: u128, name: &str, seconds: u32) -> Arc<TimelineItem> {
    let id = Uuid::from_u128(n);
    Arc::new(TimelineItem::Message {
        reply: None,
        pending: None,
        id,
        message: Arc::new(Message {
            id: Some(id.to_string()),
            content: Some("from the other side".to_owned()),
            created_at: Some(format!(
                "2026-11-20T14:{:02}:{:02}Z",
                seconds / 60,
                seconds % 60
            )),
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
    let items: Vector<_> = [message(1, "ana", 60, "hello"), bridged(2, "Wormy", 300)]
        .into_iter()
        .collect();
    let rt = runtime(items, MessageLayout::default());
    assert!(find_part(&rt, 2, "app-badge").is_some(), "after Wormy");
    assert!(
        find_part(&rt, 1, "app-badge").is_none(),
        "never after a person"
    );
}

#[test]
fn a_webhook_app_wears_the_app_badge() {
    let id = Uuid::from_u128(3);
    let app = Arc::new(TimelineItem::Message {
        reply: None,
        pending: None,
        id,
        message: Arc::new(Message {
            id: Some(id.to_string()),
            content: Some("deployed".to_owned()),
            created_at: Some("2026-11-20T14:05:00Z".to_owned()),
            webhook_id: Some(Uuid::from_u128(9).to_string()),
            ..Message::default()
        }),
        content: Arc::new(MessageContent::parse("deployed")),
    });
    let rt = runtime([app].into_iter().collect(), MessageLayout::default());
    assert!(find_part(&rt, 3, "app-badge").is_some());
}

#[test]
fn in_inline_extra_compact_a_continued_rows_text_keeps_the_column() {
    let layout = MessageLayout {
        density: Density::ExtraCompact,
        stacked: false,
        ..MessageLayout::default()
    };
    let items: Vector<_> = [bridged(4, "Wormy", 60), bridged(5, "Wormy", 90)]
        .into_iter()
        .collect();
    let rt = runtime(items, layout);
    let text_x = |n| {
        find_part(&rt, n, "content").map_or_else(
            || panic!("message {n} has its content"),
            |content| content.rect[0],
        )
    };
    assert!(
        find_part(&rt, 5, "app-badge").is_some(),
        "the hidden name keeps it"
    );
    assert!(
        (text_x(4) - text_x(5)).abs() < 0.5,
        "the text starts on the same column: {} vs {}",
        text_x(4),
        text_x(5)
    );
}
