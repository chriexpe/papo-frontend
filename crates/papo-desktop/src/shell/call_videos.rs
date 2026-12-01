//! The shell's side of the call's videos (`docs/design.md` §17.2, §17.5): what the views want
//! (`call_videos::Wanted`) from what is on screen, the presenters kept in step with it and with
//! the call, the commands that go to the SDK through the control task, and the window's poll
//! that redraws when a picture comes or goes.
//!
//! Received video follows what shows: the call's own stage on screen in a window that shows.
//! A window off screen or closed to the tray receives none, and gets it back when it shows
//! again; audio is never touched. Your preview is bound while your tile shows it (your camera on,
//! the video stage on screen) or Test camera runs through the call.
//!
//! Owns the mapping from screen to wants; the presenters are `call_videos`', the stage
//! `call_stage`'s.

use papo_sdk::{VideoKind, VideoTarget};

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
        let interest = stage
            .as_ref()
            .map(|stage| {
                stage
                    .people()
                    .iter()
                    .filter(|person| !person.you && person.camera)
                    .map(|person| VideoTarget {
                        participant: person.user,
                        kind: VideoKind::Camera,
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

    /// The window's poll: a picture came or went on a tile or on Test camera's preview (the
    /// presenters redraw their frames themselves; this redraws what shows them). Keeps the
    /// presenters in step too, so nothing that changes what shows is missed.
    pub(super) fn poll_call_videos(&mut self) -> bool {
        self.follow_call_videos();
        let tiles = self.calls.videos.pictures_changed();
        let test = self.camera_test_picture();
        let test_changed = test != self.voice.camera_test_drawn;
        self.voice.camera_test_drawn = test;
        tiles || test_changed
    }
}
