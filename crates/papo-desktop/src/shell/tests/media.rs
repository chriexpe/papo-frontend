//! Received media from the keyboard alone (`docs/design.md` §12, §14.7, §14.8), headless: O
//! on a focused message opens the viewer on its first picture, ← → step without wrapping, and
//! Escape gives the keyboard back to the picture last shown; the menu key on a picture opens the media menu
//! (Open, Save image, Save as…, Copy image; no Copy link, B-024), and its Open opens the viewer;
//! while the viewer is open the app's keys do nothing underneath it, and Jump to message closes
//! it on the message; a sensitive picture opened in the viewer stays hidden until Space reveals
//! it, in the conversation too; and the viewer's picture grows out of its box in the row.

use std::sync::Arc;

use papo_sdk::Message;
use papo_sdk_ui::TimelineItem;
use papo_sdk_ui::message_content::MessageContent;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use super::replying::{conversation, message_id};
use super::{FRAME_S, Shell, press};
use crate::menu::Entry;
use crate::timeline::rows::message_key;

/// The conversation with message 3 holding an album of two pictures.
fn with_album() -> Runtime<Shell> {
    let mut rt = conversation("");
    rt.update(|shell, _tx| {
        let id = message_id(3);
        let picture = |n: u128| {
            json!({
                "id": papo_sdk::Uuid::from_u128(0x9000 + n).to_string(),
                "mime_type": "image/jpeg",
                "original_file_name": format!("praia-{n}.jpg"),
                "size_bytes": 1000,
                "thumbnail_id": papo_sdk::Uuid::from_u128(0x9100 + n).to_string(),
                "thumbnail_width": 1024,
                "thumbnail_height": 768,
            })
        };
        let message: Message = serde_json::from_value(json!({
            "id": id.to_string(),
            "author_id": papo_sdk::Uuid::from_u128(0x4002).to_string(),
            "content": "fotos",
            "created_at": "2026-11-20T12:03:00Z",
            "attachments": [picture(1), picture(2)],
        }))
        .unwrap();
        let item = Arc::new(TimelineItem::Message {
            id,
            message: Arc::new(message),
            content: Arc::new(MessageContent::parse("fotos")),
            reply: None,
            pending: None,
        });
        let open = shell.tabs.shown_mut().unwrap();
        open.items.set(2, item);
    });
    rt.frame(FRAME_S);
    rt
}

/// The key of the element with the keyboard.
fn focused(rt: &Runtime<Shell>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused)
        .map(|element| {
            element
                .path
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned()
        })
}

fn settle(rt: &mut Runtime<Shell>) {
    for _ in 0..4 {
        rt.frame(FRAME_S);
    }
}

#[test]
fn o_opens_the_viewer_and_escape_gives_the_keyboard_back() {
    let mut rt = with_album();
    rt.update(|_shell, tx| tx.focus(message_key(message_id(3)), true));
    settle(&mut rt);
    press(&mut rt, Key::Text("o".to_owned()));
    settle(&mut rt);
    let viewer = rt.state.viewer.as_ref().expect("the viewer opened");
    assert_eq!(viewer.current, 0);
    assert_eq!(focused(&rt).as_deref(), Some("viewer"));
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("praia-1.jpg, image 1 of 2"), "{tree}");

    press(&mut rt, Key::Right);
    press(&mut rt, Key::Right);
    assert_eq!(
        rt.state.viewer.as_ref().map(|v| v.current),
        Some(1),
        "no wrap"
    );
    press(&mut rt, Key::Left);
    assert_eq!(rt.state.viewer.as_ref().map(|v| v.current), Some(0));
    press(&mut rt, Key::Right);

    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(rt.state.viewer.is_none());
    assert_eq!(
        focused(&rt),
        Some(format!("media-{}-1", message_id(3))),
        "the keyboard goes back to the picture last shown"
    );
}

#[test]
fn the_menu_key_opens_the_media_menu_and_its_open_opens_the_viewer() {
    let mut rt = with_album();
    let second = format!("media-{}-1", message_id(3));
    let target = second.clone();
    rt.update(move |_shell, tx| tx.focus(target, true));
    settle(&mut rt);
    press(&mut rt, Key::ContextMenu);
    settle(&mut rt);
    let labels: Vec<String> = rt
        .state
        .nav
        .menu
        .as_ref()
        .expect("the media menu")
        .entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Item(item) => Some(item.label.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["Open", "Save image", "Save as…", "Copy image"]);
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert_eq!(rt.state.viewer.as_ref().map(|v| v.current), Some(1));
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert_eq!(focused(&rt), Some(second));
}

#[test]
fn the_apps_keys_wait_while_the_viewer_is_open() {
    let mut rt = with_album();
    rt.update(|_shell, tx| tx.focus(message_key(message_id(3)), true));
    settle(&mut rt);
    press(&mut rt, Key::Text("o".to_owned()));
    settle(&mut rt);
    assert!(rt.state.viewer.is_some());
    let ctrl = Mods {
        cmd: true,
        ..Mods::default()
    };
    for key in [Key::Command('k'), Key::Command(',')] {
        rt.key(KeyEvent { key, mods: ctrl });
        settle(&mut rt);
    }
    press(&mut rt, Key::Down);
    settle(&mut rt);
    assert!(rt.state.jump.is_none(), "no Ctrl+K");
    assert!(rt.state.settings.is_none(), "no settings");
    assert_eq!(focused(&rt).as_deref(), Some("viewer"));
}

#[test]
fn jump_to_message_closes_the_viewer_on_the_message() {
    let mut rt = with_album();
    rt.update(|_shell, tx| tx.focus(message_key(message_id(3)), true));
    settle(&mut rt);
    press(&mut rt, Key::Text("o".to_owned()));
    settle(&mut rt);
    rt.update(Shell::viewer_jump);
    settle(&mut rt);
    assert!(rt.state.viewer.is_none());
    assert_eq!(focused(&rt), Some(format!("message-{}", message_id(3))));
}

#[test]
fn space_in_the_viewer_reveals_a_sensitive_picture() {
    let mut rt = with_album();
    rt.update(|shell, _tx| {
        let open = shell.tabs.shown_mut().unwrap();
        let Some(TimelineItem::Message { message, .. }) =
            open.items.get(2).map(|item| (**item).clone())
        else {
            panic!("the album");
        };
        let mut message = (*message).clone();
        if let Some(attachments) = message.attachments.as_mut() {
            attachments[0].moderation_status = Some("sensitive".to_owned());
        }
        let id = message_id(3);
        open.items.set(
            2,
            Arc::new(TimelineItem::Message {
                id,
                message: Arc::new(message),
                content: Arc::new(MessageContent::parse("fotos")),
                reply: None,
                pending: None,
            }),
        );
    });
    settle(&mut rt);
    rt.update(|_shell, tx| tx.focus(message_key(message_id(3)), true));
    settle(&mut rt);
    press(&mut rt, Key::Text("o".to_owned()));
    settle(&mut rt);
    assert!(rt.state.viewer_hidden(), "opened on purpose, still hidden");
    press(&mut rt, Key::Text(" ".to_owned()));
    settle(&mut rt);
    assert!(!rt.state.viewer_hidden());
    assert_eq!(
        rt.state.revealed.len(),
        1,
        "revealed in the conversation too"
    );
}

/// Pictures for the album's two attachments, as if their thumbnails had landed.
fn with_album_pictures() -> Runtime<Shell> {
    let mut rt = with_album();
    rt.update(|shell, _tx| {
        let images = rune::ImageCache::new(Arc::new(|| {}));
        let account = shell.tabs.shown().unwrap().key.account;
        for n in [1u128, 2] {
            let key = crate::media_store::MediaKey::attachment(
                account,
                papo_sdk::Uuid::from_u128(0x9000 + n),
            );
            let want = crate::media_store::Want {
                key,
                thumbnail: true,
                drawn: papo_sdk_ui::MediaBox {
                    width_pt: 32.0,
                    height_pt: 24.0,
                    fit: papo_sdk_ui::MediaFit::Fill,
                },
                scale: 1.0,
                hidden: false,
                box_pt: 448.0,
                box_px: 448.0,
                gif: false,
            };
            let image = images.rgba(64, 48, vec![200; 64 * 48 * 4]);
            let _ = image.wait();
            for job in shell.media.want([want]) {
                shell.media.landed(job, Some(image.clone()), 0);
            }
        }
    });
    settle(&mut rt);
    rt
}

#[test]
fn the_viewer_grows_out_of_the_pictures_box() {
    let mut rt = with_album_pictures();
    let cell = format!("media-{}-0", message_id(3));
    let boxed = rt.presented(&cell).expect("the picture's box").0;
    rt.update(|_shell, tx| tx.focus(message_key(message_id(3)), true));
    settle(&mut rt);
    press(&mut rt, Key::Text("o".to_owned()));
    let handovers = rt.matched_handovers();
    let [handover] = handovers.as_slice() else {
        panic!("one picture handed over: {handovers:?}");
    };
    assert!(
        handover.from.ends_with(&format!("{cell}/#0")),
        "{}",
        handover.from
    );
    assert!(handover.to.ends_with("viewer-stage/#0"), "{}", handover.to);
    assert!(
        (handover.from_rect[2] - boxed[2]).abs() < 1.0,
        "it leaves from the box"
    );
    // It grows frame by frame toward its place in the room.
    let mut widths = Vec::new();
    for _ in 0..4 {
        rt.frame(FRAME_S);
        let picture = rt
            .elements()
            .into_iter()
            .find(|element| element.path.ends_with("viewer-stage/#0"))
            .expect("the viewer's picture");
        widths.push(picture.rect[2]);
    }
    assert!(
        widths.windows(2).all(|pair| pair[1] >= pair[0]),
        "{widths:?}"
    );
    assert!(widths[0] > boxed[2] && widths[3] > widths[0], "{widths:?}");
}

#[test]
fn closing_shrinks_the_picture_back_into_its_box() {
    let mut rt = with_album_pictures();
    let cell = format!("media-{}-0", message_id(3));
    rt.update(|_shell, tx| tx.focus(message_key(message_id(3)), true));
    settle(&mut rt);
    press(&mut rt, Key::Text("o".to_owned()));
    settle(&mut rt);
    press(&mut rt, Key::Escape);
    let handovers = rt.matched_handovers();
    let [handover] = handovers.as_slice() else {
        panic!("one picture handed back: {handovers:?}");
    };
    assert!(
        handover.from.ends_with("viewer-stage/#0"),
        "{}",
        handover.from
    );
    assert!(
        handover.to.ends_with(&format!("{cell}/#0")),
        "{}",
        handover.to
    );
}
