//! The shell's side of how the call shows besides its stage (`docs/design.md` §17.2, §17.4): the
//! pill's Video and Show the call here, the stage's shrink (or a voice stage's grow) and Hide
//! chat, and the video following you off a stage you were watching. The stage's drag edge is
//! `call_stage_edge`'s, the floating video `call_floating`'s.
//!
//! Owns these presses; the choices are `call_presentation`'s, the pill's buttons `call_pill`'s.

use papo_sdk::VideoKind;
use rune::Tx;

use super::Shell;
use crate::call::shown::Stage;
use crate::call_presentation::Elsewhere;
use crate::call_spotlight::TileKey;
use crate::voice_settings::{CallControls, LeavingShows};

impl Shell {
    /// The pill's Video: the floating video shown or hidden.
    pub(crate) fn call_video_pressed(&mut self) {
        self.calls.presentation.video_pressed();
        self.follow_call_videos();
    }

    /// The stage's ⌃ (or its way back): shrunk to the strip, receiving no video, or grown.
    pub(crate) fn call_shrink_pressed(&mut self) {
        // A voice-only stage has no video to shrink: the button grows it into its room of
        // avatars, or puts the strip back.
        let voice = self
            .call
            .active()
            .is_some_and(|active| !self.call.stage(active.account, active.channel).has_video());
        if voice {
            self.calls.presentation.voice_grow_pressed();
        } else {
            self.calls.presentation.shrink_pressed();
        }
        self.follow_call_videos();
    }

    /// Hide chat, or Show chat.
    pub(crate) fn call_chat_pressed(&mut self) {
        self.calls.presentation.chat_pressed();
    }

    /// Whether the shown conversation is the call's own channel with its chat hidden and its
    /// video stage showing: the stage takes the conversation.
    pub(crate) fn call_chat_hidden_here(&self) -> bool {
        let presentation = &self.calls.presentation;
        if !presentation.chat_hidden() || presentation.shrunk() {
            return false;
        }
        let Some(active) = self.call.active() else {
            return false;
        };
        self.shown_call_channel()
            .is_some_and(|key| key.account == active.account && key.channel == active.channel)
            && self.call.stage(active.account, active.channel).has_video()
    }

    /// The client's call's stage while it shows outside its channel: brought here, as picture
    /// in picture, or in the call viewer.
    pub(super) fn call_shown_elsewhere(&self) -> Option<Stage> {
        let presentation = &self.calls.presentation;
        let shows = presentation.elsewhere() != Elsewhere::Pill || presentation.viewer().is_some();
        let active = self.call.active().filter(|_| shows)?;
        Some(self.call.stage(active.account, active.channel))
    }

    /// The presentation follows the client's call: a new call (or none) starts over, and a
    /// call viewer it closes leaves its full screen.
    pub(super) fn presentation_follows_call(&mut self, tx: &mut Tx) {
        let call = self
            .call
            .active()
            .map(|active| (active.account, active.attempt));
        if let Some(closed) = self.calls.presentation.observe(call) {
            if closed.entered_full_screen {
                tx.set_full_screen(false);
            }
            // The keyboard goes back to where the viewer opened from.
            tx.focus_when_shown(closed.from, true);
        }
        let Some(active) = self.call.active() else {
            return;
        };
        let stage = self.call.stage(active.account, active.channel);
        // A viewed picture that left gives the viewer's Grid, for good.
        let on_stage = crate::call_spotlight::on_stage(stage.people());
        self.calls.presentation.viewer_lost(&on_stage);
        let video = stage
            .people()
            .iter()
            .any(|person| !person.you && (person.camera || person.sharing));
        let started = self.calls.presentation.video_seen(video);
        // Picture in picture with nobody's video left goes back to the pill: it would show
        // nothing.
        if self.calls.presentation.elsewhere() == Elsewhere::Video && !video {
            self.calls.presentation.show(Elsewhere::Pill);
        }
        // A camera or a share coming on while you're in another conversation brings what
        // leaving would (Christian, 2026-12-02).
        let in_its_channel = self
            .shown_call_channel()
            .is_some_and(|key| key.account == active.account && key.channel == active.channel);
        // A stage shrunk to stop its video doesn't send it after you either.
        if started && !in_its_channel && !self.calls.presentation.shrunk() {
            let follows = self.leaving_follows();
            self.calls.presentation.left_stage(true, follows);
        }
        // Hide chat ends with the video stage: the chat doesn't vanish again with a camera.
        if !stage.has_video() {
            self.calls.presentation.show_chat();
        }
    }

    /// You left a call channel's stage: if it was the call's and showed video, the call follows
    /// you as Voice and video › Leaving the call's channel says.
    pub(super) fn left_call_stage(&mut self, stage: Option<(papo_sdk::AccountId, papo_sdk::Uuid)>) {
        let Some((account, channel)) = stage else {
            return;
        };
        // Watching: someone else's video showed there (yours alone, or a voice call, isn't).
        let watching = self
            .call
            .active()
            .is_some_and(|active| active.account == account && active.channel == channel)
            && !self.calls.presentation.shrunk()
            && featured_video(
                &self.calls.spotlight,
                self.call.stage(account, channel).people(),
            )
            .is_some();
        let follows = self.leaving_follows();
        self.calls.presentation.left_stage(watching, follows);
    }

    /// What follows you out of a call's channel with video on, as Voice and video › Leaving the
    /// call's channel says; above your account (the sidebar docked) there is no floating pill,
    /// and no choice: the video floats.
    fn leaving_follows(&self) -> Elsewhere {
        let settings = self.voice_settings();
        match (self.call_controls_place(), settings.leaving) {
            (CallControls::AboveAccount, _) | (_, LeavingShows::PictureInPicture) => {
                Elsewhere::Video
            }
            (CallControls::Floating, LeavingShows::Here) => Elsewhere::Here,
            (CallControls::Floating, LeavingShows::Pill) => Elsewhere::Pill,
        }
    }

    /// The call's stage as it shows elsewhere, when the window shows another conversation:
    /// what the stage-here and the floating video draw from.
    pub(super) fn call_stage_elsewhere(&self) -> Option<Stage> {
        let active = self.call.active()?;
        let own = self
            .shown_call_channel()
            .is_some_and(|key| key.account == active.account && key.channel == active.channel);
        (!own).then(|| self.call.stage(active.account, active.channel))
    }
}

/// The featured picture (`Spotlight::featured`) while it is someone else's video that is on:
/// what the floating video shows, and whether leaving a stage was watching anything.
pub(super) fn featured_video(
    spotlight: &crate::call_spotlight::Spotlight,
    people: &[crate::call::shown::Person],
) -> Option<TileKey> {
    // Only tiles with video are candidates: a hand-spotlit camera turned off gives way.
    let with_video: Vec<TileKey> = crate::call_spotlight::on_stage(people)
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
        .collect();
    spotlight.featured(&with_video)
}
