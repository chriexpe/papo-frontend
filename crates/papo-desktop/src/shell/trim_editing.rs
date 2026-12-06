//! The shell's side of a recording's trim in the editor (`docs/design.md`
//! §14.10, the audio editor): the recording read from staging for its
//! waveform and a player of its own, playing only inside the kept part, and
//! the playhead following it. Drags, keys and fields are `trim_input`'s;
//! the trim itself is `image_editor::trim`'s; the timeline's look
//! `image_editor::timeline`'s.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use papo_sdk::{AccountId, StagedAttachment};
use papo_sdk_ui::Waveform;
use rune::Tx;

use super::Shell;
use super::staged_files::read_staged;
use crate::image_editor::trim::TrimEdit;
use crate::playback::{Player, PlayerSetup, PlayerState, SeekMode};

/// How often the playhead moves while it plays.
const PLAYHEAD_TICK: Duration = Duration::from_millis(33);
/// How many ticks (about a second) Play waits for the player to say
/// Playing before its state counts again: a play that ended between two
/// ticks never says it.
const STARTING_TICKS: u8 = 30;
/// How near a handle a press grabs it, in points.
pub(crate) const HANDLE_GRAB_PT: f32 = 12.0;

/// A recording's sound, or a video's preview and strip, in the editor.
#[derive(Default)]
pub(crate) struct EditorMedia {
    pub(crate) waveform: Option<Waveform>,
    /// A video's frames, drawn over its timeline.
    pub(crate) preview: Option<rune::NativeSurface>,
    /// A video's thumbnails across its timeline, each once decoded.
    pub(crate) thumbnails: Vec<Option<rune::NativeSurface>>,
    player: Option<Box<dyn Player>>,
    /// Play was asked and the player has not said Playing yet: until it
    /// does (or these ticks pass), its time and an end are from before the
    /// seek.
    starting: Option<u8>,
    /// Ends the waveform's read once the editor closes.
    pub(super) stop_reading: Arc<AtomicBool>,
}

impl Drop for EditorMedia {
    fn drop(&mut self) {
        self.stop_reading.store(true, Ordering::Relaxed);
    }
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
            .map_or(0, |edit| edit.trim.player_ms(edit.trim.kept().start_us));
        let engine = self.videos.engine();
        let updates = sdk.updates();
        let stop_reading = self.editor.as_ref().map_or_else(
            || Arc::new(AtomicBool::new(true)),
            |open| Arc::clone(&open.media.stop_reading),
        );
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
                engine.read_audio(bytes, None, &|_| {}, &stop_reading)
            })
            .await;
            let read = read.ok().and_then(Result::ok);
            let duration_ms = read.as_ref().and_then(|read| read.duration_ms);
            let waveform = read.and_then(|read| read.waveform);
            updates.send(move |shell| shell.trim_waveform_read(opening, waveform, duration_ms));
        });
    }

    pub(super) fn trim_player_changed_for(&mut self, opening: u64) -> bool {
        self.trim_player_changed(opening)
    }

    pub(super) fn trim_player_opened(&mut self, opening: u64, player: Box<dyn Player>) -> bool {
        let Some(open) = self.editor.as_mut().filter(|open| open.opening == opening) else {
            return false;
        };
        open.media.player = Some(player);
        true
    }

    /// The recording was read: its waveform, and for one the SDK can't cut, its length, so it
    /// can still be listened to.
    pub(super) fn trim_waveform_read(
        &mut self,
        opening: u64,
        waveform: Option<Waveform>,
        duration_ms: Option<u64>,
    ) -> bool {
        let Some(open) = self.editor.as_mut().filter(|open| open.opening == opening) else {
            return false;
        };
        open.media.waveform = waveform;
        if let Some(duration_ms) = duration_ms {
            open.editor.set_listening(duration_ms);
        }
        true
    }

    /// The player ended or failed: playing stops, the playhead back at the
    /// kept part's start. An end from before a Play still starting is old.
    fn trim_player_changed(&mut self, opening: u64) -> bool {
        let Some(open) = self.editor.as_mut().filter(|open| open.opening == opening) else {
            return false;
        };
        let Some(state) = open
            .media
            .player
            .as_ref()
            .map(|player| player.status().state)
        else {
            return false;
        };
        let ended = match state {
            PlayerState::Failed(_) => true,
            PlayerState::Playing => {
                open.media.starting = None;
                false
            }
            PlayerState::Ended => open.media.starting.is_none(),
            PlayerState::Loading | PlayerState::Paused => false,
        };
        if ended {
            self.stop_trim_playing();
            if let Some(edit) = self.trim_edit() {
                edit.trim.seek(edit.trim.kept().start_us);
            }
        }
        ended
    }

    pub(super) fn trim_edit(&mut self) -> Option<&mut TrimEdit> {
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
        let loaded = self
            .editor
            .as_ref()
            .is_some_and(|open| open.media.player.is_some());
        if !loaded {
            return;
        }
        // One sound at a time: messages' audio pauses, videos and players go quiet.
        self.quiet_other_media();
        self.quiet_players();
        let Some(open) = self.editor.as_mut() else {
            return;
        };
        let (Some(edit), Some(player)) = (open.editor.trim.as_mut(), open.media.player.as_ref())
        else {
            return;
        };
        let from_us = edit.trim.play_from_us();
        edit.trim.seek(from_us);
        player.seek(edit.trim.player_ms(from_us), SeekMode::Accurate);
        player.play();
        edit.playing = true;
        open.media.starting = Some(STARTING_TICKS);
    }

    /// Pauses, the playhead where it stopped.
    fn stop_trim_playing(&mut self) {
        let Some(open) = self.editor.as_mut() else {
            return;
        };
        open.media.starting = None;
        let Some(edit) = open.editor.trim.as_mut() else {
            return;
        };
        edit.playing = false;
        if let Some(player) = open.media.player.as_ref() {
            player.pause();
        }
    }

    /// The window's clock while the recording plays: the playhead follows
    /// the player, and playing stops at the end handle.
    pub(super) fn poll_trim_playing(&mut self, tx: &mut Tx) -> bool {
        let Some(open) = self.editor.as_mut() else {
            return false;
        };
        let (Some(edit), Some(player)) = (open.editor.trim.as_mut(), open.media.player.as_ref())
        else {
            return false;
        };
        if !edit.playing {
            return false;
        }
        let status = player.status();
        let failed = matches!(status.state, PlayerState::Failed(_));
        if let Some(ticks) = open.media.starting
            && !failed
        {
            // Its time is from before the seek until it plays.
            if status.state == PlayerState::Playing || ticks == 0 {
                open.media.starting = None;
            } else {
                open.media.starting = Some(ticks - 1);
                tx.wake_after(PLAYHEAD_TICK);
                return false;
            }
        }
        let at_us = edit.trim.grid_us_at(status.position_ms);
        let end_us = edit.trim.kept().end_us;
        if failed || at_us >= end_us || status.state == PlayerState::Ended {
            open.media.starting = None;
            player.pause();
            edit.playing = false;
            edit.trim.seek(edit.trim.kept().start_us);
            return true;
        }
        edit.trim.seek(at_us);
        tx.wake_after(PLAYHEAD_TICK);
        true
    }

    /// A playing player goes where the playhead was put; a paused video shows the frame there.
    pub(super) fn follow_playhead(&mut self) {
        let Some(open) = self.editor.as_mut() else {
            return;
        };
        let (Some(edit), Some(player)) = (open.editor.trim.as_ref(), open.media.player.as_ref())
        else {
            return;
        };
        if edit.playing {
            player.seek(
                edit.trim.player_ms(edit.trim.play_from_us()),
                SeekMode::Accurate,
            );
        } else if open.media.preview.is_some() {
            player.seek(
                edit.trim.player_ms(edit.trim.playhead_us),
                SeekMode::Accurate,
            );
        }
    }

    /// A paused video shows the frame at `at_us` (a handle being dragged), the playhead left
    /// where it is. The player keeps only the newest seek, so a drag's many moves cost one.
    pub(super) fn editor_preview_at(&mut self, at_us: u64) {
        let Some(open) = self.editor.as_mut() else {
            return;
        };
        let (Some(edit), Some(player)) = (open.editor.trim.as_ref(), open.media.player.as_ref())
        else {
            return;
        };
        if !edit.playing && open.media.preview.is_some() {
            player.seek(edit.trim.player_ms(at_us), SeekMode::Accurate);
        }
    }
}
