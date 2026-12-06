//! The shell's side of the call's videos (`docs/design.md` §17.2, §17.5): what the views want
//! (`call_videos::Wanted`) from what is on screen, the presenters kept in step with it and with
//! the call, the commands that go to the SDK through the control task, and the window's poll
//! that redraws when a picture comes, goes or gets stuck.
//!
//! Received video follows what is actually seen, in a window that shows: the call viewer alone
//! while it is open (it covers the whole window, stage and floating video alike), else the call's
//! stage (in its channel, or brought here, not shrunk) or the floating video.
//! A window off screen or closed to the tray receives none, and gets it back when it shows
//! again; audio is never touched. Your preview is bound while your tile shows it (your camera on,
//! and your tile visible on the stage or in the viewer) or Test camera runs through the call.
//!
//! Owns the mapping from screen to wants; the presenters are `call_videos`', the stage
//! `call_stage`'s.

use std::time::Duration;

use papo_sdk::{VideoKind, VideoTarget};
use rune::Tx;

use super::{Presence, Shell};
use crate::call::control::Command;
use crate::call_spotlight::TileKey;
use crate::call_videos::Wanted;

impl Shell {
    /// Brings the call's presenters in step with the call and the screen, and asks the SDK for
    /// what changed. Cheap when nothing did: it asks nothing then.
    pub(crate) fn follow_call_videos(&mut self) {
        // What is received follows who is placed: place first, so both agree at once.
        self.place_calls();
        let wanted = self.wanted_videos();
        let commands = self.calls.videos.reconcile(self.call.active(), &wanted);
        for (account, attempt, video) in commands {
            let Some(sender) = &self.calls.commands else {
                log::debug!("a call video before the SDK opened was dropped");
                return;
            };
            if sender
                .send(Command::Video {
                    account,
                    attempt,
                    video,
                })
                .is_err()
            {
                log::debug!("a call video after the SDK shut down was dropped");
            }
        }
    }

    /// What the views want of the call's videos now.
    fn wanted_videos(&self) -> Wanted {
        let Some(active) = self.call.active() else {
            return Wanted::default();
        };
        let in_test = self.camera_test_in_call();
        let on_screen = self.window.presence == Presence::Shown;
        let stage = self.call.stage(active.account, active.channel);
        let people = stage.people();
        // While the call viewer is open it covers the whole window (stage and floating video
        // alike, §17.7), so only what it shows is wanted.
        let shown: Vec<TileKey> = if !on_screen {
            Vec::new()
        } else if let Some(tiles) = self.call_viewer_tiles() {
            tiles
        } else {
            // Only the tiles placed: a camera waiting in the avatar row isn't received.
            let mut tiles = if self.client_stage_drawn() && stage.has_video() {
                self.calls
                    .places
                    .stage
                    .placed()
                    .map(crate::call_places::Placement::drawn)
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            // The floating picture, and the talker in its corner by the viewer's rule (the one
            // talking now, and one recent, so a quick back-and-forth doesn't resubscribe).
            if let Some(floating) = self
                .floating_tile()
                .filter(|tile| tile.user != active.account.user())
            {
                let recent = self.call.recent_talkers();
                for tile in super::call_viewer::alone_tiles(floating, people, &recent) {
                    if !tiles.contains(&tile) {
                        tiles.push(tile);
                    }
                }
            }
            tiles
        };
        let mut interest: Vec<VideoTarget> = Vec::new();
        for tile in shown
            .iter()
            .copied()
            .filter(|tile| has_video(people, *tile))
        {
            let target = VideoTarget {
                participant: tile.user,
                kind: tile.kind,
            };
            if !interest.contains(&target) {
                interest.push(target);
            }
        }
        let your_tile = TileKey::camera(active.account.user());
        Wanted {
            preview: in_test || (shown.contains(&your_tile) && active.settings.camera_on),
            // Test camera draws it as others see it; your tile, as a mirror.
            mirrored: !in_test,
            interest,
        }
    }

    /// The window's poll: a picture came, went, changed shape or got stuck on a tile, or came or
    /// went on Test camera's preview (the presenters redraw their frames themselves; this redraws
    /// what shows them), and the wake for the next picture that would get stuck. Nothing polls:
    /// frames wake the window, and a stuck picture is a timed wake.
    pub(super) fn poll_call_videos(&mut self, clock_s: f64, tx: &mut Tx) -> bool {
        let now = (self.instants)();
        let refresh = self.calls.videos.refresh(now);
        if let Some(at) = refresh.wake_at {
            let wait = at.saturating_duration_since(now);
            let wake_s = clock_s + wait.as_secs_f64();
            if self
                .calls
                .stuck_wake_s
                .is_none_or(|planned| planned <= clock_s || wake_s < planned)
            {
                self.calls.stuck_wake_s = Some(wake_s);
                tx.wake_after(wait.max(Duration::from_millis(1)));
            }
        }
        let test = self.camera_test_picture();
        let test_changed = test != self.voice.camera_test_drawn;
        self.voice.camera_test_drawn = test;
        refresh.changed || test_changed
    }
}

/// Whether `tile` is someone else's video that is on: their camera, or a screen they share.
fn has_video(people: &[crate::call::shown::Person], tile: TileKey) -> bool {
    people.iter().any(|person| {
        person.user == tile.user
            && !person.you
            && match tile.kind {
                VideoKind::Screen => person.sharing,
                VideoKind::Camera => person.camera,
            }
    })
}
