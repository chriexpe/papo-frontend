//! The shell's side of a recording's trim in the editor (`docs/design.md`
//! §14.10, the audio editor): the recording read from staging for its
//! waveform and a player of its own, playing only inside the kept part, and
//! the stage's drags and keys, the handles' keys and the Start and End
//! fields. The trim itself is `image_editor::trim`'s; the timeline's look
//! `image_editor::timeline`'s.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use papo_sdk::{AccountId, StagedAttachment};
use papo_sdk_ui::Waveform;
use rune::{Drag, Key, KeyEvent, Phase, TextEdit, Tx};

use super::Shell;
use super::staged_files::read_staged;
use crate::image_editor::trim::{Handle, STAGE_STEP_US, TrimEdit, share_of};
use crate::playback::{Player, PlayerSetup, PlayerState, SeekMode};

/// How often the playhead moves while it plays.
const PLAYHEAD_TICK: Duration = Duration::from_millis(33);
/// How near a handle a press grabs it, in points.
pub(crate) const HANDLE_GRAB_PT: f32 = 12.0;

/// A recording's sound in the editor.
#[derive(Default)]
pub(crate) struct EditorAudio {
    pub(crate) waveform: Option<Waveform>,
    player: Option<Box<dyn Player>>,
}

impl Shell {
    /// Reads the recording for `opening`: its waveform, and a player paused
    /// at the kept part's start.
    pub(super) fn read_for_trim(
        &mut self,
        account: AccountId,
        staged: StagedAttachment,
        opening: u64,
    ) {
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let start_ms = self
            .trim_edit()
            .map_or(0, |edit| edit.trim.kept().start_us / 1000);
        let engine = self.videos.engine();
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            let Ok(session) = client.session(account) else {
                return;
            };
            let Some(bytes) = read_staged(&session, &staged, papo_sdk::MAX_ATTACHMENT_BYTES).await
            else {
                return;
            };
            let bytes: Arc<[u8]> = Arc::from(bytes);
            let changed_updates = updates.clone();
            let changed: crate::playback::Changed = Arc::new(move || {
                changed_updates.send(move |shell| shell.trim_player_changed(opening));
            });
            let setup = PlayerSetup {
                frame_px: None,
                playing: false,
                start_ms,
                muted: false,
                volume: 1.0,
                looping: false,
            };
            let player = engine.open(
                crate::playback::in_memory(Arc::clone(&bytes)),
                setup,
                None,
                changed,
            );
            updates.send(move |shell| shell.trim_player_opened(opening, player));
            let read = tokio::task::spawn_blocking(move || {
                engine.read_audio(bytes, None, &|_| {}, &AtomicBool::new(false))
            })
            .await;
            let waveform = read
                .ok()
                .and_then(Result::ok)
                .and_then(|read| read.waveform);
            updates.send(move |shell| shell.trim_waveform_read(opening, waveform));
        });
    }

    fn trim_player_opened(&mut self, opening: u64, player: Box<dyn Player>) -> bool {
        let Some(open) = self.editor.as_mut().filter(|open| open.opening == opening) else {
            return false;
        };
        open.audio.player = Some(player);
        true
    }

    fn trim_waveform_read(&mut self, opening: u64, waveform: Option<Waveform>) -> bool {
        let Some(open) = self.editor.as_mut().filter(|open| open.opening == opening) else {
            return false;
        };
        open.audio.waveform = waveform;
        true
    }

    /// The player ended or failed: playing stops at the kept part's start.
    fn trim_player_changed(&mut self, opening: u64) -> bool {
        let Some(open) = self.editor.as_mut().filter(|open| open.opening == opening) else {
            return false;
        };
        let ended = open.audio.player.as_ref().is_some_and(|player| {
            matches!(
                player.status().state,
                PlayerState::Ended | PlayerState::Failed(_)
            )
        });
        if ended {
            self.stop_trim_playing();
        }
        ended
    }

    fn trim_edit(&mut self) -> Option<&mut TrimEdit> {
        self.editor.as_mut()?.editor.trim.as_mut()
    }

    /// Space, or the play button: plays from the playhead (from the start
    /// handle when it is outside the kept part), or pauses.
    pub(crate) fn editor_trim_toggle_play(&mut self) {
        let playing = self.trim_edit().is_some_and(|edit| edit.playing);
        if playing {
            self.stop_trim_playing();
            return;
        }
        // One sound at a time: a message's audio pauses.
        self.pause_audio();
        let Some(open) = self.editor.as_mut() else {
            return;
        };
        let (Some(edit), Some(player)) = (open.editor.trim.as_mut(), open.audio.player.as_ref())
        else {
            return;
        };
        let from_us = edit.trim.play_from_us();
        edit.trim.seek(from_us);
        player.seek(from_us / 1000, SeekMode::Accurate);
        player.play();
        edit.playing = true;
    }

    /// Pauses, the playhead where it stopped (at the start handle once it
    /// reached the end).
    fn stop_trim_playing(&mut self) {
        let Some(open) = self.editor.as_mut() else {
            return;
        };
        let Some(edit) = open.editor.trim.as_mut() else {
            return;
        };
        edit.playing = false;
        if let Some(player) = open.audio.player.as_ref() {
            player.pause();
        }
    }

    /// The window's clock while the recording plays: the playhead follows
    /// the player, and playing stops at the end handle.
    pub(super) fn poll_trim_playing(&mut self, tx: &mut Tx) -> bool {
        let Some(open) = self.editor.as_mut() else {
            return false;
        };
        let (Some(edit), Some(player)) = (open.editor.trim.as_mut(), open.audio.player.as_ref())
        else {
            return false;
        };
        if !edit.playing {
            return false;
        }
        let status = player.status();
        let at_us = status.position_ms * 1000;
        let end_us = edit.trim.kept().end_us;
        if at_us >= end_us || status.state == PlayerState::Ended {
            player.pause();
            edit.playing = false;
            edit.trim.seek(edit.trim.kept().start_us);
            return true;
        }
        edit.trim.seek(at_us);
        tx.wake_after(PLAYHEAD_TICK);
        true
    }

    /// A drag on the timeline: near a handle it moves the handle, elsewhere
    /// the playhead.
    pub(crate) fn editor_trim_drag(&mut self, drag: &Drag) {
        let width_pt = drag.w.max(1.0);
        let share = drag.x / width_pt;
        let grab = HANDLE_GRAB_PT / width_pt;
        let Some(edit) = self.trim_edit() else {
            return;
        };
        match drag.phase {
            Phase::Down => edit.press(share, grab),
            Phase::Move => edit.drag(share),
            Phase::Up => edit.release(),
        }
        self.follow_playhead();
    }

    /// A drag on `handle` itself, on a timeline `width_pt` wide: it follows
    /// the pointer from where the handle was.
    pub(crate) fn editor_trim_handle_drag(
        &mut self,
        handle: Handle,
        drag: &mut Drag,
        width_pt: f32,
    ) {
        let Some(edit) = self.trim_edit() else {
            return;
        };
        let duration = edit.trim.duration_us();
        match drag.phase {
            Phase::Down => {
                let kept = edit.trim.kept();
                let at = match handle {
                    Handle::Start => kept.start_us,
                    Handle::End => kept.end_us,
                };
                drag.data = share_of(at, duration);
                edit.held = Some(handle);
            }
            Phase::Move => edit.drag(drag.data + drag.dx / width_pt.max(1.0)),
            Phase::Up => edit.release(),
        }
    }

    /// A playing player goes where the playhead was put.
    fn follow_playhead(&mut self) {
        let Some(open) = self.editor.as_mut() else {
            return;
        };
        let (Some(edit), Some(player)) = (open.editor.trim.as_ref(), open.audio.player.as_ref())
        else {
            return;
        };
        if edit.playing {
            player.seek(edit.trim.play_from_us() / 1000, SeekMode::Accurate);
        }
    }

    /// A key on the timeline: Space plays, ← → move the playhead (⇧ a
    /// frame), I and O put the start and end at it, Home and End take it to
    /// the kept part's ends, 0 keeps everything again.
    pub(crate) fn editor_trim_stage_key(&mut self, key: &KeyEvent) -> bool {
        if key.mods.ctrl || key.mods.alt || key.mods.logo {
            return false;
        }
        if matches!(&key.key, Key::Text(text) if text == " ") {
            self.editor_trim_toggle_play();
            return true;
        }
        let Some(edit) = self.trim_edit() else {
            return false;
        };
        let step = if key.mods.shift {
            edit.trim.fine_step_us()
        } else {
            STAGE_STEP_US
        };
        let playhead = edit.trim.playhead_us;
        match &key.key {
            Key::Left => edit.trim.seek(playhead.saturating_sub(step)),
            Key::Right => edit.trim.seek(playhead.saturating_add(step)),
            Key::Home => edit.trim.seek(edit.trim.kept().start_us),
            Key::End => edit.trim.seek(edit.trim.kept().end_us),
            Key::Text(text) => match text.as_str() {
                "i" | "I" => edit.trim.set(Handle::Start, playhead),
                "o" | "O" => edit.trim.set(Handle::End, playhead),
                "0" => edit.trim.reset(),
                _ => return false,
            },
            _ => return false,
        }
        edit.show_kept();
        self.follow_playhead();
        true
    }

    /// ← → on a handle: 0.1 s (a frame when frames are longer), ⇧ 1 s.
    pub(crate) fn editor_trim_handle_key(&mut self, handle: Handle, key: &KeyEvent) -> bool {
        if key.mods.ctrl || key.mods.alt || key.mods.logo {
            return false;
        }
        let Some(edit) = self.trim_edit() else {
            return false;
        };
        let step = if key.mods.shift {
            STAGE_STEP_US
        } else {
            edit.trim.handle_step_us()
        };
        match &key.key {
            Key::Left => edit.trim.nudge(handle, step, true),
            Key::Right => edit.trim.nudge(handle, step, false),
            _ => return false,
        }
        edit.show_kept();
        true
    }

    /// The Start field's text.
    pub(crate) fn editor_trim_start_mut(&mut self) -> &mut TextEdit {
        self.trim_field_mut(Handle::Start)
    }

    /// The End field's text.
    pub(crate) fn editor_trim_end_mut(&mut self) -> &mut TextEdit {
        self.trim_field_mut(Handle::End)
    }

    fn trim_field_mut(&mut self, handle: Handle) -> &mut TextEdit {
        let Shell {
            editor,
            search_spare,
            ..
        } = self;
        if let Some(edit) = editor.as_mut().and_then(|open| open.editor.trim.as_mut()) {
            return edit.field_mut(handle);
        }
        *search_spare = TextEdit::new("");
        search_spare
    }

    /// Enter in the Start or End field moves its handle to the typed time.
    pub(crate) fn editor_trim_field_key(&mut self, handle: Handle, key: &KeyEvent) -> bool {
        if !matches!(&key.key, Key::Enter) {
            return false;
        }
        if let Some(edit) = self.trim_edit() {
            edit.commit(handle);
        }
        true
    }

    /// Reset: the whole recording kept again.
    pub(crate) fn editor_trim_reset(&mut self) {
        if let Some(edit) = self.trim_edit() {
            edit.trim.reset();
            edit.show_kept();
        }
    }

    /// Before Save: times still typed in the fields go to their handles.
    pub(super) fn commit_trim_fields(&mut self) {
        if let Some(edit) = self.trim_edit() {
            edit.commit(Handle::Start);
            edit.commit(Handle::End);
        }
    }
}
