//! The shell's side of the call's videos (`docs/design.md` §17.2, §17.5): what the views want
//! (`call_videos::Wanted`) from what is on screen, the presenters kept in step with it and with
//! the call, the commands that go to the SDK through the control task, and the window's poll
//! that redraws when a picture comes, goes or gets stuck.
//!
//! Received video follows what shows: the call's own stage on screen in a window that shows.
//! A window off screen or closed to the tray receives none, and gets it back when it shows
//! again; audio is never touched. Your preview is bound while your tile shows it (your camera on,
//! the video stage on screen) or Test camera runs through the call.
//!
//! Owns the mapping from screen to wants; the presenters are `call_videos`', the stage
//! `call_stage`'s.

use std::time::Duration;

use papo_sdk::{VideoKind, VideoTarget};
use rune::Tx;

use super::{Presence, Shell};
use crate::call::control::Command;
use crate::call_videos::Wanted;

impl Shell {
    /// Brings the call's presenters in step with the call and the screen, and asks the SDK for
    /// what changed. Cheap when nothing did: it asks nothing then.
    pub(crate) fn follow_call_videos(&mut self) {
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
        let stage_shown = on_screen
            && self
                .shown_call_channel()
                .is_some_and(|key| key.account == active.account && key.channel == active.channel);
        let stage = stage_shown
            .then(|| self.call.stage(active.account, active.channel))
            .filter(crate::call::shown::Stage::has_video);
        // Every tile on the stage shows its picture, spotlit or in the column.
        let interest = stage
            .as_ref()
            .map(|stage| {
                let people = stage.people();
                crate::call_stage::tiles::on_stage(people)
                    .into_iter()
                    .filter(|tile| {
                        people.iter().any(|person| {
                            person.user == tile.user
                                && !person.you
                                && match tile.kind {
                                    VideoKind::Screen => person.sharing,
                                    VideoKind::Camera => person.camera,
                                }
                        })
                    })
                    .map(|tile| VideoTarget {
                        participant: tile.user,
                        kind: tile.kind,
                    })
                    .collect()
            })
            .unwrap_or_default();
        Wanted {
            preview: in_test || (stage.is_some() && active.settings.camera_on),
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

impl Shell {
    /// A press on a tile, or Enter or Space on it, or its Spotlight / Show everyone: spotlights
    /// it, or puts everyone back from the spotlit one (§17.2).
    pub(crate) fn call_tile_pressed(&mut self, tile: crate::call_spotlight::TileKey) {
        let Some(key) = self.shown_call_channel() else {
            return;
        };
        let stage = self.call.stage(key.account, key.channel);
        let on_stage = crate::call_stage::tiles::on_stage(stage.people());
        self.calls.spotlight.pressed(tile, &on_stage);
    }

    /// The spotlight follows the client's call: a new call starts in the grid, and the newest
    /// share is known.
    pub(super) fn spotlight_follows_call(&mut self) {
        let active = self.call.active();
        let call = active.map(|active| (active.account, active.attempt));
        let me = active.map(|active| active.account.user());
        let sharing: Vec<papo_sdk::Uuid> = active
            .map(|active| {
                active
                    .participants
                    .iter()
                    .filter(|participant| Some(participant.user) != me)
                    .filter(|participant| {
                        participant
                            .device
                            .is_some_and(|device| device.screen_sharing)
                    })
                    .map(|participant| participant.user)
                    .collect()
            })
            .unwrap_or_default();
        self.calls.spotlight.observe(call, sharing);
    }
}
