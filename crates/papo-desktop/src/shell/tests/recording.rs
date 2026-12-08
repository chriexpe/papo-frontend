//! Recording a voice message in the shell, headless (the recorder Christian approved on
//! 2026-12-03): 🎙 beside the paperclip, left out while editing; while recording the field's row
//! is the recorder and 🎙 is ■, the text, reply bar and tray kept; ✕ and Escape discard and give
//! the field back; ■ before the SDK answers stops it as soon as it does; leaving the
//! conversation or opening Settings stops it; a result lands in its own conversation's tray,
//! never the one shown, and the notice says where it went or why it ended early.

use std::sync::Arc;

use papo_sdk::{MAX_ATTACHMENT_BYTES, RecordingEnd};
use rune::{Key, Runtime};

use super::composer::{channel_id, load, shown, writing};
use super::navigation::{click, focused};
use super::tray::{names, tile};
use super::{FRAME_S, Shell, press, tree};
use crate::composer::COMPOSER_KEY;
use crate::composer::recorder_view::{RECORD_CANCEL_KEY, RecorderShown};
use crate::composer::squircles::{ATTACH_KEY, RECORD_KEY};
use crate::composer::tray::{TileKind, TileSource};
use crate::notice::Refusal;
use crate::shell::recording_results::Landed;

const RECORDER_KEY: &str = "composer-recorder";

/// #general with `draft` typed, recording for 7 s.
fn recording(draft: &str) -> Runtime<Shell> {
    let mut rt = writing(draft);
    rt.update(|shell, _tx| {
        let key = shown(shell);
        shell.recording_for_test(
            key,
            RecorderShown::Recording {
                elapsed_ms: 7_400,
                levels: Arc::from([-60_i8, -30, -12, -6].as_slice()),
            },
        );
    });
    rt.frame(FRAME_S);
    rt
}

fn landed(name: &str, ended: RecordingEnd) -> Landed {
    Landed {
        name: name.to_owned(),
        size_bytes: 48_000,
        source: TileSource::Fixture,
        ended,
    }
}

fn notice(rt: &Runtime<Shell>) -> Option<String> {
    match &rt.state.notice.as_ref()?.refusal {
        Refusal::Recording(words) => Some(words.clone()),
        _ => None,
    }
}

#[test]
fn the_microphone_squircle_sits_beside_the_paperclip_and_leaves_while_editing() {
    let rt = writing("");
    assert!(rt.find(ATTACH_KEY).is_some());
    assert!(rt.find(RECORD_KEY).is_some());
    assert!(tree(&rt).contains("Record a voice message"));
    let mut rt = rt;
    rt.update(|shell, _tx| {
        let key = shown(shell);
        let _ = shell.composer.start_edit(
            key,
            papo_sdk::Uuid::from_u128(9),
            super::composer::plain("editada"),
        );
    });
    rt.frame(FRAME_S);
    assert!(rt.find(RECORD_KEY).is_none(), "left out, never greyed");
}

#[test]
fn recording_turns_the_field_row_into_the_recorder_and_keeps_the_draft() {
    let mut rt = recording("ouve isso");
    rt.update(|shell, _tx| {
        let key = shown(shell);
        let tiles = vec![tile(shell, "praia.jpg", TileKind::Image)];
        let _ = shell.composer.attach(key, tiles);
    });
    rt.frame(FRAME_S);
    assert!(rt.find(RECORDER_KEY).is_some());
    assert!(
        rt.find(COMPOSER_KEY).is_none(),
        "the field's row is the recorder"
    );
    assert_eq!(names(&rt), ["praia.jpg"], "the tray stays");
    let spoken = tree(&rt);
    assert!(spoken.contains("Stop recording"), "🎙 is ■");
    assert!(spoken.contains("Recording, 0:07"));
    assert!(spoken.contains("Discard recording"));

    // ✕ discards and gives the field back, its text untouched.
    click(&mut rt, RECORD_CANCEL_KEY);
    assert!(rt.find(RECORDER_KEY).is_none());
    assert_eq!(rt.state.composer.shown().unwrap().1.edit.text, "ouve isso");
    assert_eq!(focused(&rt).as_deref(), Some(COMPOSER_KEY));
    assert!(tree(&rt).contains("Record a voice message"));
}

#[test]
fn escape_on_stop_discards() {
    let mut rt = recording("");
    click(&mut rt, RECORD_KEY);
    // Pressed before the SDK answered: the stop waits for the handle.
    assert_eq!(rt.state.recording_stop_wanted(), Some(true));
    assert_eq!(focused(&rt).as_deref(), Some(RECORD_KEY));
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.recording_stop_wanted(), None, "discarded");
    assert!(rt.find(RECORDER_KEY).is_none());
}

#[test]
fn leaving_the_conversation_or_opening_settings_stops_the_recording_there() {
    let mut rt = recording("");
    click(&mut rt, &format!("channel-{}", channel_id(2)));
    load(&mut rt, "");
    assert_eq!(rt.state.recording_stop_wanted(), Some(true));
    assert!(
        rt.find(RECORDER_KEY).is_none(),
        "#media shows its own field"
    );

    let mut rt = recording("");
    rt.update(Shell::toggle_settings);
    rt.frame(FRAME_S);
    assert_eq!(rt.state.recording_stop_wanted(), Some(true));
}

#[test]
fn a_recording_lands_in_its_own_conversation_and_says_so_when_it_is_not_shown() {
    let mut rt = writing("");
    let general = rt.state.composer.shown().unwrap().0;
    click(&mut rt, &format!("channel-{}", channel_id(2)));
    load(&mut rt, "");
    rt.update(move |shell, tx| {
        shell.recording_landed(
            general,
            "#general",
            MAX_ATTACHMENT_BYTES,
            landed("audio_20261203_140502.ogg", RecordingEnd::Stopped),
            tx,
        );
    });
    rt.frame(FRAME_S);
    assert!(names(&rt).is_empty(), "#media's tray is untouched");
    assert_eq!(
        notice(&rt).as_deref(),
        Some("Your recording was kept in #general.")
    );
    click(&mut rt, &format!("channel-{}", channel_id(1)));
    assert_eq!(names(&rt), ["audio_20261203_140502.ogg"]);
    let tile = &rt.state.composer.shown().unwrap().1.tray.tiles()[0];
    assert_eq!(tile.kind, TileKind::Audio);
}

#[test]
fn a_recording_ended_early_says_why() {
    let mut rt = writing("");
    rt.update(|shell, tx| {
        let key = shown(shell);
        shell.recording_landed(
            key,
            "#general",
            MAX_ATTACHMENT_BYTES,
            landed("audio_1.ogg", RecordingEnd::LimitReached),
            tx,
        );
    });
    rt.frame(FRAME_S);
    assert_eq!(
        notice(&rt).as_deref(),
        Some("Recording stopped at the 100 MB limit.")
    );
    rt.update(|shell, tx| {
        let key = shown(shell);
        shell.recording_landed(
            key,
            "#general",
            MAX_ATTACHMENT_BYTES,
            landed("audio_2.ogg", RecordingEnd::MicrophoneTaken),
            tx,
        );
    });
    rt.frame(FRAME_S);
    assert_eq!(
        notice(&rt).as_deref(),
        Some("Recording stopped. The call is using the microphone.")
    );
    assert_eq!(names(&rt), ["audio_1.ogg", "audio_2.ogg"]);
}

#[test]
fn a_full_tray_refuses_the_recording_it_cannot_hold() {
    let mut rt = writing("");
    rt.update(|shell, tx| {
        let key = shown(shell);
        let tiles = (0..papo_sdk::MAX_ATTACHMENTS_PER_MESSAGE)
            .map(|n| tile(shell, &format!("{n}.pdf"), TileKind::File))
            .collect();
        let _ = shell.composer.attach(key, tiles);
        shell.recording_landed(
            key,
            "#general",
            MAX_ATTACHMENT_BYTES,
            landed("audio_3.ogg", RecordingEnd::Stopped),
            tx,
        );
    });
    rt.frame(FRAME_S);
    assert!(!names(&rt).contains(&"audio_3.ogg".to_owned()));
    assert!(rt.state.notice.is_some(), "it says so");
}

#[test]
fn no_file_joins_a_conversation_while_it_records() {
    let mut rt = recording("");
    let key = shown(&rt.state);
    let words = Some("Finish the recording to attach files.");
    rt.update(Shell::attach_pressed);
    rt.frame(FRAME_S);
    assert_eq!(notice(&rt).as_deref(), words, "the paperclip and Ctrl+O");
    rt.state.notice = None;
    rt.update(|shell, _tx| shell.drop_hovered(true));
    assert!(rt.state.takes_drags(), "the drop card says why");
    assert!(matches!(
        rt.state.drop_target(),
        Some(crate::drop_card::DropTarget::Recording)
    ));
    rt.update(|shell, _tx| shell.files_dropped(&["/tmp/a.png".into()]));
    // Files a chooser or paste read before the recording began are dropped as they join.
    rt.update(move |shell, tx| {
        shell.copies_started_for_test(key, tx);
    });
    rt.frame(FRAME_S);
    assert_eq!(notice(&rt).as_deref(), words);
    assert_eq!(names(&rt), Vec::<String>::new());
}

#[test]
fn hiding_or_closing_stops_an_opening_recorder_and_keeps_its_draft() {
    for close in [false, true] {
        let mut rt = recording("keep");
        rt.update(|shell, tx| {
            if close {
                shell.window_closing(tx);
            } else {
                shell.window_visibility(false, tx);
            }
        });
        assert_eq!(rt.state.recording_stop_wanted(), Some(true));
        assert_eq!(rt.state.composer.shown().unwrap().1.edit.text, "keep");
    }
}
