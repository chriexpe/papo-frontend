//! What assistive technology receives from message content: a hidden
//! spoiler's words reach no node of the tree (text runs, values, labels),
//! only its reveal button does, until it is revealed; reading boundaries
//! and days are named separators.

use std::sync::Arc;

use imbl::Vector;
use papo_sdk::Uuid;
use papo_sdk_ui::TimelineItem;
use papo_sdk_ui::message_content::{Block, CustomEmojiRef, Inline, MessageContent, TextStyle};
use rune::Runtime;

use super::{Host, key, message, runtime, until_idle};
use crate::design::MessageLayout;
use crate::strings;
use crate::timeline::TimelineHost;
use crate::timeline::content::Press;

/// Every property of every node assistive technology is sent, text runs
/// included (`accessibility_json` leaves those out).
fn whole_tree(rt: &Runtime<Host>) -> String {
    format!("{:?}", rt.accessibility_tree().nodes)
}

/// Message `n` laid out from `content` instead of parsed from its body.
fn message_of(n: u128, content: MessageContent) -> Arc<TimelineItem> {
    let item = message(n, "ana", u32::try_from(n).unwrap_or(0) * 60, "");
    let TimelineItem::Message {
        reply,
        pending,
        id,
        message,
        ..
    } = item.as_ref()
    else {
        unreachable!("`message` builds a message");
    };
    Arc::new(TimelineItem::Message {
        reply: reply.clone(),
        pending: pending.clone(),
        id: *id,
        message: message.clone(),
        content: Arc::new(content),
    })
}

fn words(text: &str) -> Inline {
    Inline::Text {
        text: text.to_owned(),
        style: TextStyle::default(),
        link: None,
        allow_tokens: true,
        origin: papo_sdk_ui::message_content::LinkOrigin::None,
    }
}

/// A word in each kind of hidden spoiler, and the messages that carry them:
/// a short one, one long enough to wrap, Unicode, a mention, a custom emoji,
/// bold and code inside one, one nested in another.
fn spoilers() -> (Vec<&'static str>, Vector<Arc<TimelineItem>>) {
    let long = format!(
        "before ||{}longwrapsecret at the very end|| after",
        "the butler did it in the library with the candlestick ".repeat(4)
    );
    let mention = format!(
        "hey ||{} mentionsecret|| ok",
        papo_sdk::mentions::encode_user_mention(Uuid::from_u128(5))
    );
    let gato = CustomEmojiRef {
        id: Uuid::from_u128(7),
        name: "gatosecret".into(),
    };
    let emoji = MessageContent::parse_with_custom_emojis(
        "look ||:gatosecret: emojisecret|| there",
        &[gato],
    );
    let nested = MessageContent {
        blocks: vec![Block::Paragraph(vec![
            words("start "),
            Inline::Spoiler(vec![
                words("outersecret "),
                Inline::Spoiler(vec![words("innersecret")]),
                words(" tailsecret"),
            ]),
            words(" end"),
        ])],
    };
    let items = Vector::from(vec![
        message(1, "ana", 0, "it was ||shortsecret|| all along"),
        message(2, "ana", 60, &long),
        message(3, "ana", 120, "日本 ||秘密のことば 🔒 unicodesecret|| です"),
        message(4, "ana", 180, &mention),
        message_of(5, emoji),
        message(6, "ana", 360, "a ||**boldsecret** `codesecret`|| b"),
        message_of(7, nested),
        message(8, "ana", 480, "run `cargo test` now"),
    ]);
    let secrets = vec![
        "shortsecret",
        "longwrapsecret",
        "butler",
        "秘密",
        "🔒",
        "unicodesecret",
        "mentionsecret",
        "gatosecret",
        "emojisecret",
        "boldsecret",
        "codesecret",
        "outersecret",
        "innersecret",
        "tailsecret",
    ];
    (secrets, items)
}

#[test]
fn a_hidden_spoiler_reaches_assistive_technology_only_as_its_reveal_button() {
    let (secrets, items) = spoilers();
    let rt = runtime(items, MessageLayout::default());
    let tree = whole_tree(&rt);
    for secret in &secrets {
        assert!(!tree.contains(secret), "{secret:?} reaches the tree");
    }
    // A chip's padding is not read either.
    for words in [
        "it was",
        "all along",
        "日本",
        "です",
        "before",
        "start",
        "run cargo test now",
    ] {
        assert!(
            tree.contains(words),
            "the words around a spoiler are read: {words:?}"
        );
    }
    // Each outer spoiler is one button; the nested one is enclosed, so it has none.
    assert_eq!(tree.matches(strings::spoiler_hidden()).count(), 7);
}

#[test]
fn revealing_a_spoiler_gives_its_words_to_assistive_technology() {
    let (secrets, items) = spoilers();
    let mut rt = runtime(items, MessageLayout::default());
    // The first button in the tree is message 1's.
    let reveal = Press::Spoiler(0).id();
    assert!(rt.accessibility_action(&reveal, rune::accesskit::Action::Click, None));
    until_idle(&mut rt);
    assert_eq!(rt.state.open.revealed(Uuid::from_u128(1)), &[0]);
    assert!(whole_tree(&rt).contains("shortsecret"));
    for n in 2..=7 {
        let id = Uuid::from_u128(n);
        rt.update(move |host, tx| {
            host.content_pressed(key(), id, Press::Spoiler(0), tx);
            host.content_pressed(key(), id, Press::Spoiler(1), tx);
        });
    }
    until_idle(&mut rt);
    let tree = whole_tree(&rt);
    for secret in &secrets {
        assert!(tree.contains(secret), "{secret:?} is read once revealed");
    }
    assert!(!tree.contains(strings::spoiler_hidden()));
}

/// The node keyed `key` in the dumped tree.
fn node(tree: &serde_json::Value, key: &str) -> Option<serde_json::Value> {
    if tree["key"] == key {
        return Some(tree.clone());
    }
    tree["children"]
        .as_array()?
        .iter()
        .find_map(|child| node(child, key))
}

#[test]
fn reading_boundaries_and_days_are_named_separators_no_key_stops_at() {
    // The test clock's today (2026-11-20).
    let today = 20_777;
    let items = Vector::from(vec![
        message(1, "ana", 0, "first"),
        Arc::new(TimelineItem::DateSeparator {
            day: today,
            before: Uuid::from_u128(2),
        }),
        Arc::new(TimelineItem::UnreadMarker {
            before: Uuid::from_u128(2),
        }),
        message(2, "bia", 60, "second"),
    ]);
    let rt = runtime(items, MessageLayout::default());
    let tree = rt.accessibility_json();
    let boundary = node(&tree, "boundary").expect("the divider is in the tree");
    // AccessKit's splitter is AT-SPI's and UIA's separator.
    assert_eq!(boundary["role"], "splitter", "{boundary}");
    assert_eq!(boundary["name"], strings::new_messages_spoken());
    let day_key = format!("d{}", Uuid::from_u128(2));
    let day = node(&tree, &day_key).expect("the day is in the tree");
    assert_eq!(day["role"], "splitter", "{day}");
    assert_eq!(day["name"], strings::today(), "{day}");
    for separator in [&boundary, &day] {
        assert!(
            separator.get("children").is_none(),
            "heard once: {separator}"
        );
        let actions = separator["actions"].to_string();
        assert!(
            !actions.contains("focus") && !actions.contains("click"),
            "no key stops at it and nothing presses it: {separator}"
        );
    }
}

/// Message 1, "run `cargo test` now" (its run padded for the chip), edited at `edited_at`.
fn edited_with_a_chip(edited_at: &str) -> Arc<TimelineItem> {
    let item = message(1, "ana", 0, "run `cargo test` now");
    let TimelineItem::Message {
        id,
        message,
        content,
        ..
    } = item.as_ref()
    else {
        unreachable!("`message` builds a message");
    };
    let mut changed = (**message).clone();
    changed.edited_at = Some(edited_at.to_owned());
    Arc::new(TimelineItem::Message {
        reply: None,
        pending: None,
        id: *id,
        message: Arc::new(changed),
        content: content.clone(),
    })
}

#[test]
fn an_edited_message_with_a_chip_is_still_heard_as_edited() {
    let rt = runtime(
        Vector::from(vec![edited_with_a_chip("2026-11-20T14:05:00Z")]),
        MessageLayout::default(),
    );
    let tree = whole_tree(&rt);
    assert!(tree.contains("run cargo test now"), "the words are read");
    assert!(
        tree.contains("Edited"),
        "the edit is announced through its note"
    );
    // An edit time that does not read gives no note: the marker's words are read instead.
    let rt = runtime(
        Vector::from(vec![edited_with_a_chip("not a time")]),
        MessageLayout::default(),
    );
    assert!(whole_tree(&rt).contains(strings::edited()));
}
