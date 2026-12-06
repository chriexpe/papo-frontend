//! "Open this link?", headless: the one confirmation shape, with the box
//! that trusts the host as its foot row's note.

use super::navigation::{click, focused, with_servers};
use super::*;
use crate::links::Prompt;

/// The app asking about a link to `example.org`.
fn asking() -> Runtime<Shell> {
    let mut rt = with_servers();
    rt.update(|shell, _tx| {
        shell.content.link = Some(Prompt {
            url: "https://example.org/page".to_owned(),
            host: "example.org".to_owned(),
            always: false,
        });
    });
    rt.frame(FRAME_S);
    rt
}

fn rect(rt: &Runtime<Shell>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key}"))
        .rect
}

#[test]
fn the_link_question_opens_on_cancel_and_return_keeps_the_link_closed() {
    let mut rt = asking();
    assert_eq!(focused(&rt).as_deref(), Some("open-link-cancel"));
    press(&mut rt, Key::Enter);
    assert!(rt.find("open-link").is_none());
    assert!(rt.state.content.link.is_none());
    assert!(!rt.state.content.trusted.contains("example.org"));
}

#[test]
fn the_trust_box_is_the_foot_row_s_note_left_of_the_buttons() {
    let mut rt = asking();
    let always = rect(&rt, "open-link-always");
    let cancel = rect(&rt, "open-link-cancel");
    let open = rect(&rt, "open-link-confirm");
    assert!(always[0] + always[2] <= cancel[0], "left of Cancel");
    let label = rect(&rt, "open-link-always-label");
    assert!(
        label[0] + label[2] <= cancel[0],
        "its words wrap before Cancel"
    );
    assert!(cancel[0] < open[0], "Cancel, then the action");
    let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.0;
    assert!(
        (middle(always) - middle(cancel)).abs() < 1.0,
        "on one row: {always:?} {cancel:?}"
    );
    click(&mut rt, "open-link-always");
    assert!(
        rt.state
            .content
            .link
            .as_ref()
            .is_some_and(|prompt| prompt.always)
    );
}

#[test]
fn a_bare_address_in_a_message_is_a_link_that_asks_first() {
    use std::sync::Arc;

    use papo_sdk_ui::TimelineItem;
    use papo_sdk_ui::message_content::MessageContent;

    let mut rt = replying::conversation("");
    let words = "olha https://example.org/page.";
    rt.update(move |shell, _tx| {
        let open = shell.tabs.shown_mut().unwrap();
        let Some(TimelineItem::Message {
            id,
            message,
            reply,
            pending,
            ..
        }) = open.items.get(2).map(|item| item.as_ref().clone())
        else {
            panic!("message 3");
        };
        open.items.set(
            2,
            Arc::new(TimelineItem::Message {
                id,
                // A new message, so its row is built again.
                message: Arc::new(papo_sdk::Message {
                    content: Some(words.to_owned()),
                    ..(*message).clone()
                }),
                content: Arc::new(MessageContent::parse(words)),
                reply,
                pending,
            }),
        );
    });
    for _ in 0..4 {
        rt.frame(FRAME_S);
    }
    let (x, y) = rt
        .find("https://example.org/page")
        .expect("the address is a link, without the full stop");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME_S);
    let asked = rt
        .state
        .content
        .link
        .as_ref()
        .map(|prompt| prompt.url.clone());
    assert_eq!(asked.as_deref(), Some("https://example.org/page"));
}
