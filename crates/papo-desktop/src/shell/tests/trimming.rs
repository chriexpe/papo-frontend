//! A recording's trim in the editor, headless (`docs/design.md` §14.10, the
//! audio editor): a recording the SDK can cut opens on a timeline, I and O
//! put the handles at the playhead, a typed time moves a handle, Save keeps
//! the snapped range and the tile shows the kept length with its mark;
//! a recording without a grid opens without one, and Reset keeps it whole.

use papo_sdk::TrimGrid;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::composer::{shown, writing};
use super::tray::{key_with, shift_tab, tile};
use super::{FRAME_S, Shell, tree};
use crate::composer::tray::{Inspection, Tile, TileKind};
use crate::image_editor::timeline::TRIM_KEY;
use crate::image_editor::trim::Handle;

/// 9.4 s of 48 kHz Opus in 20 ms frames, as the recorder writes it.
fn voice_grid() -> TrimGrid {
    TrimGrid::new(48_000, 451_200, 960, 312).unwrap()
}

/// #general with one recording in its tray, inspected with `trimming`, the
/// editor open on it.
fn editing_recording(trimming: Option<TrimGrid>) -> Runtime<Shell> {
    let mut rt = writing("");
    rt.update(|shell, tx| {
        let key = shown(shell);
        let audio = tile(shell, "audio_20261203_141502.ogg", TileKind::Audio);
        let id = audio.id;
        let _ = shell.composer.attach(key, vec![audio]);
        shell.tile_read(key, id, Inspection::CleanableMedia { trimming }, None, tx);
    });
    rt.frame(FRAME_S);
    shift_tab(&mut rt);
    key_with(&mut rt, Key::Enter, Mods::default());
    rt
}

fn recording(rt: &Runtime<Shell>) -> Tile {
    rt.state
        .composer
        .shown()
        .and_then(|(_, draft)| draft.tray.tiles().first().cloned())
        .expect("the recording")
}

fn stage_key(rt: &mut Runtime<Shell>, text: &str) {
    rt.update(|shell, _tx| {
        shell.editor_trim_stage_key(&KeyEvent {
            key: Key::Text(text.into()),
            mods: Mods::default(),
        });
    });
}

fn save(rt: &mut Runtime<Shell>) {
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    key_with(rt, Key::Enter, ctrl);
}

#[test]
fn a_recording_opens_on_its_timeline_and_saves_the_snapped_range() {
    let mut rt = editing_recording(Some(voice_grid()));
    assert!(tree(&rt).contains(TRIM_KEY), "{}", tree(&rt));
    rt.update(|shell, _tx| {
        let edit = shell
            .editor
            .as_mut()
            .and_then(|open| open.editor.trim.as_mut());
        edit.expect("a trim").trim.seek(1_234_000);
    });
    stage_key(&mut rt, "i");
    rt.update(|shell, _tx| {
        let edit = shell
            .editor
            .as_mut()
            .and_then(|open| open.editor.trim.as_mut());
        edit.expect("a trim").trim.seek(7_800_000);
    });
    stage_key(&mut rt, "o");
    save(&mut rt);
    assert!(rt.state.editor.is_none());
    let kept = recording(&rt).edit.trim.expect("trimmed");
    assert_eq!(voice_grid().snap(kept), Some(kept), "saved on the grid");
    assert!(kept.start_us <= 1_234_000 && 1_234_000 - kept.start_us < 20_000);
    assert!(kept.end_us >= 7_800_000 && kept.end_us - 7_800_000 < 20_000);
    // The tile says it goes trimmed, and how long it plays.
    let tree = tree(&rt);
    assert!(tree.contains("trimmed"), "{tree}");
    assert!(tree.contains("0:06.5") || tree.contains("0:06.6"), "{tree}");
}

#[test]
fn a_typed_time_moves_its_handle_and_reset_keeps_it_whole() {
    let mut rt = editing_recording(Some(voice_grid()));
    rt.update(|shell, tx| {
        shell.editor_trim_start_mut().replace_text("0:02,5");
        shell.editor_trim_field_key(
            Handle::Start,
            &KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            },
            tx,
        );
    });
    let start = rt
        .state
        .editor
        .as_ref()
        .and_then(|open| open.editor.trim.as_ref())
        .map(|edit| edit.trim.kept().start_us);
    assert!(start.is_some_and(|start| start <= 2_500_000 && 2_500_000 - start < 20_000));
    stage_key(&mut rt, "0");
    save(&mut rt);
    assert_eq!(recording(&rt).edit.trim, None);
}

#[test]
fn a_recording_the_sdk_cannot_cut_still_plays_without_handles() {
    let mut rt = editing_recording(None);
    assert!(rt.state.editor.is_some());
    // Until it is read there is nothing to draw; once read, it plays, with nothing to cut.
    assert!(!tree(&rt).contains(TRIM_KEY));
    let opening = rt.state.editor.as_ref().map(|open| open.opening).unwrap();
    rt.update(|shell, _tx| {
        shell.trim_waveform_read(opening, None, Some(5_018));
    });
    rt.frame(FRAME_S);
    let tree = tree(&rt);
    assert!(
        tree.contains(TRIM_KEY) && tree.contains("editor-trim-play"),
        "{tree}"
    );
    assert!(!tree.contains("editor-trim-start") && !tree.contains("editor-trim-reset"));
    // I, O and 0 cut nothing here, and Save keeps no trim.
    stage_key(&mut rt, "i");
    stage_key(&mut rt, "0");
    save(&mut rt);
    assert_eq!(recording(&rt).edit.trim, None);
}

#[test]
fn play_after_the_end_waits_for_the_player_instead_of_stopping_at_once() {
    use super::audio::Fake;
    use crate::playback::PlayerState;
    let mut rt = editing_recording(Some(voice_grid()));
    let opening = rt.state.editor.as_ref().map(|open| open.opening).unwrap();
    // The player stopped at the end last time: until it plays again, its state is that.
    rt.update(|shell, _tx| {
        let ended = Fake {
            state: PlayerState::Ended,
            position_ms: 9_400,
        };
        shell.trim_player_opened(opening, Box::new(ended));
        shell.editor_trim_toggle_play();
    });
    rt.update(|shell, tx| {
        shell.poll_trim_playing(tx);
    });
    let playing = |rt: &Runtime<Shell>| {
        rt.state
            .editor
            .as_ref()
            .and_then(|open| open.editor.trim.as_ref())
            .map(|edit| (edit.playing, edit.trim.playhead_us))
    };
    assert_eq!(playing(&rt).map(|(on, _)| on), Some(true));
    // Playing, it reaches the end handle: it stops, the playhead back at the start.
    rt.update(|shell, _tx| {
        let at_end = Fake {
            state: PlayerState::Playing,
            position_ms: 9_400,
        };
        shell.trim_player_opened(opening, Box::new(at_end));
    });
    rt.update(|shell, tx| {
        shell.poll_trim_playing(tx);
    });
    assert_eq!(playing(&rt), Some((false, 0)));
}

#[test]
fn a_player_that_fails_or_never_says_playing_does_not_stay_playing() {
    use super::audio::Fake;
    use crate::playback::{PlaybackFailure, PlayerState};
    let playing = |rt: &Runtime<Shell>| {
        rt.state
            .editor
            .as_ref()
            .and_then(|open| open.editor.trim.as_ref())
            .is_some_and(|edit| edit.playing)
    };
    // Fails on Play.
    let mut rt = editing_recording(Some(voice_grid()));
    let opening = rt.state.editor.as_ref().map(|open| open.opening).unwrap();
    rt.update(|shell, tx| {
        let paused = Fake {
            state: PlayerState::Paused,
            position_ms: 0,
        };
        shell.trim_player_opened(opening, Box::new(paused));
        shell.editor_trim_toggle_play();
        let failed = Fake {
            state: PlayerState::Failed(PlaybackFailure::Broken),
            position_ms: 0,
        };
        shell.trim_player_opened(opening, Box::new(failed));
        shell.poll_trim_playing(tx);
    });
    assert!(!playing(&rt));
    // Played and ended between two ticks: it never said Playing.
    let mut rt = editing_recording(Some(voice_grid()));
    let opening = rt.state.editor.as_ref().map(|open| open.opening).unwrap();
    rt.update(|shell, tx| {
        let ended = Fake {
            state: PlayerState::Ended,
            position_ms: 9_400,
        };
        shell.trim_player_opened(opening, Box::new(ended));
        shell.editor_trim_toggle_play();
        for _ in 0..40 {
            shell.poll_trim_playing(tx);
        }
    });
    assert!(!playing(&rt));
}

/// #general with one recording in its tray, not inspected yet, the editor open on it.
fn editing_before_inspection() -> (Runtime<Shell>, crate::composer::tray::TileId) {
    let mut rt = writing("");
    let mut id = None;
    rt.update(|shell, _tx| {
        let key = shown(shell);
        let audio = tile(shell, "audio_20261204_101500.ogg", TileKind::Audio);
        id = Some(audio.id);
        let _ = shell.composer.attach(key, vec![audio]);
    });
    rt.frame(FRAME_S);
    shift_tab(&mut rt);
    key_with(&mut rt, Key::Enter, Mods::default());
    (rt, id.unwrap())
}

#[test]
fn an_inspection_landing_after_the_editor_opened_brings_the_handles_and_keeps_edits() {
    let (mut rt, id) = editing_before_inspection();
    assert!(!tree(&rt).contains("editor-trim-start"));
    assert!(
        !tree(&rt).contains("editor-anonymize"),
        "not known to be cleanable yet"
    );
    rt.update(|shell, _tx| {
        if let Some(open) = shell.editor.as_mut() {
            open.editor.name.replace_text("memo");
        }
        shell.editor_name_changed();
    });
    rt.update(|shell, tx| {
        let key = shown(shell);
        let inspection = Inspection::CleanableMedia {
            trimming: Some(voice_grid()),
        };
        shell.tile_read(key, id, inspection, None, tx);
    });
    rt.frame(FRAME_S);
    let tree = tree(&rt);
    assert!(
        tree.contains("editor-trim-start") && tree.contains("editor-anonymize"),
        "{tree}"
    );
    let name = rt
        .state
        .editor
        .as_ref()
        .map(|open| open.editor.name.text.clone());
    assert_eq!(name.as_deref(), Some("memo"), "what was typed stays");
}

#[test]
fn another_tile_s_inspection_leaves_the_open_editor_alone() {
    let (mut rt, id) = editing_before_inspection();
    rt.update(|shell, tx| {
        let key = shown(shell);
        let other = tile(shell, "other.ogg", TileKind::Audio);
        let other_id = other.id;
        assert_ne!(other_id, id);
        let _ = shell.composer.attach(key, vec![other]);
        let inspection = Inspection::CleanableMedia {
            trimming: Some(voice_grid()),
        };
        shell.tile_read(key, other_id, inspection, None, tx);
    });
    rt.frame(FRAME_S);
    assert!(!tree(&rt).contains("editor-trim-start"));
}

#[test]
fn a_listening_editor_gains_its_handles_and_keeps_its_playhead() {
    let (mut rt, id) = editing_before_inspection();
    let opening = rt.state.editor.as_ref().map(|open| open.opening).unwrap();
    rt.update(|shell, _tx| {
        shell.trim_waveform_read(opening, None, Some(9_400));
        if let Some(edit) = shell
            .editor
            .as_mut()
            .and_then(|open| open.editor.trim.as_mut())
        {
            edit.trim.seek(3_000_000);
        }
    });
    rt.update(|shell, tx| {
        let key = shown(shell);
        let inspection = Inspection::CleanableMedia {
            trimming: Some(voice_grid()),
        };
        shell.tile_read(key, id, inspection, None, tx);
    });
    rt.frame(FRAME_S);
    let edit = rt
        .state
        .editor
        .as_ref()
        .and_then(|open| open.editor.trim.as_ref());
    assert!(edit.is_some_and(|edit| edit.adjustable && edit.trim.playhead_us == 3_000_000));
    assert!(tree(&rt).contains("editor-trim-start"));
}
