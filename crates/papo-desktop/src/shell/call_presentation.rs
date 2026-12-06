//! The shell's side of how the call shows besides its stage (`docs/design.md` §17.2, §17.4): the
//! pill's Video and Show the call here, the floating video under the pill (or beside the pill
//! above your account), the stage's shrink and Hide chat, and the video following you off a stage
//! you were watching. The stage's drag edge is `call_stage_edge`'s.
//!
//! The floating video shows one picture: the stage's spotlight, else the newest share, else the
//! newest camera (`Spotlight::featured`), one gap under the floating pill with its left edge on
//! the pill's, 360 pt wide or up to 8 pt from the conversation's right edge, whichever is less,
//! and as tall as its picture's shape, never past the composer's lines nor into the header (a tall
//! picture is narrower); with Call controls above your account it floats in the conversation's
//! bottom-left corner, 16 pt in, above the composer. The pointer or the keyboard on it shows Full
//! screen and ✕ (the same as the pill's Video). It shows only someone else's video that is on, and
//! never in the call's own channel: there the stage is the call.
//!
//! Owns these presses and the floating video's place and look; the choices are
//! `call_presentation`'s, the pill's buttons `call_pill`'s.

use papo_sdk::VideoKind;
use rune::{Curve, Cx, Easing, El, SurfaceFit, Transition, Tx, el, icon, row, text};

use super::Shell;
use crate::call::shown::Stage;
use crate::call_layout::tile_aspect;
use crate::call_pill::CALL_PILL_KEY;
use crate::call_presentation::Elsewhere;
use crate::call_spotlight::TileKey;
use crate::call_video::CallVideo;
use crate::call_videos::VideoKey;
use crate::design::{
    Look, SPACE_LG, TILE_BUTTON_GAP_PT, TILE_BUTTON_ICON_PT, TILE_BUTTON_PT, TILE_CHIP_GAP_PT,
    TILE_CHIP_INSET_PT, TILE_CHIP_MARK_PT, TILE_CHIP_PAD_PT, TILE_CHIP_PT, TILE_CHIP_RADIUS,
    TILE_RADIUS, TYPE_SMALL_MEDIUM, TileInk,
};
use crate::icons::{FULLSCREEN, SCREEN_SHARE, X};
use crate::message_media::video_bar::{glass, tint};
use crate::strings;
use crate::voice_settings::{CallControls, LeavingShows};

/// The floating video's width, at most (§17.4).
const FLOATING_WIDTH_PT: f32 = 360.0;
/// Its least distance from the conversation's right edge.
const FLOATING_EDGE_PT: f32 = 8.0;
/// Its distance from the conversation's left edge, above your account's pill (§17.3).
const FLOATING_CORNER_PT: f32 = 16.0;
/// The floating video's key.
pub(crate) const FLOATING_VIDEO_KEY: &str = "call-floating-video";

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
    /// call's channel says; above your account there is no floating pill, and no choice: the
    /// video floats.
    fn leaving_follows(&self) -> Elsewhere {
        let settings = self.voice_settings();
        match (settings.controls, settings.leaving) {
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

    /// The picture the floating video shows, while it shows.
    pub(super) fn floating_tile(&self) -> Option<TileKey> {
        if self.calls.presentation.elsewhere() != Elsewhere::Video {
            return None;
        }
        // Only beside a pill that shows the call.
        self.call_pill()?;
        let stage = self.call_stage_elsewhere()?;
        featured_video(&self.calls.spotlight, stage.people())
    }

    /// The floating video, pinned in the window; none while it doesn't show.
    pub(super) fn floating_video_view(&self, cx: &Cx<Shell>, look: &Look) -> Option<El> {
        let tile = self.floating_tile()?;
        let stage = self.call_stage_elsewhere()?;
        let person = stage
            .people()
            .iter()
            .find(|person| person.user == tile.user)?;
        let video = self
            .calls
            .videos
            .video(VideoKey::Person(tile.user, tile.kind))
            .filter(|video| video.has_picture());
        let aspect = tile_aspect(video.and_then(CallVideo::picture_aspect));
        let [conv_x, conv_y, conv_w, conv_h] = self.conversation_rect;
        let gap = look.space(SPACE_LG);
        let (x, top) = match self.voice_settings().controls {
            CallControls::Floating => {
                let [pill_x, pill_y, _, pill_h] = cx.layout(CALL_PILL_KEY)?;
                (pill_x, Some(pill_y + pill_h + gap))
            }
            CallControls::AboveAccount => (conv_x + FLOATING_CORNER_PT, None),
        };
        let mut width = FLOATING_WIDTH_PT
            .min(conv_x + conv_w - FLOATING_EDGE_PT - x)
            .max(TILE_BUTTON_PT * 2.0);
        // Never past the composer's lines, nor into the header: a tall picture is narrower.
        let bottom_pt = conv_y + conv_h - self.floating_insets_pt[1] - gap;
        let top_pt = top.unwrap_or(conv_y + self.floating_insets_pt[0] + gap);
        let room_pt = (bottom_pt - top_pt).max(TILE_BUTTON_PT * 2.0);
        if width / aspect > room_pt {
            width = (room_pt * aspect).floor();
        }
        let height = (width / aspect).round();
        let y = top.unwrap_or(bottom_pt - height);
        let ink = TileInk::of(look);
        let radius = look.radius(TILE_RADIUS);
        let own_name = person.name.as_deref().unwrap_or(strings::someone());
        let name = match tile.kind {
            VideoKind::Screen => strings::call_screen_of(own_name),
            VideoKind::Camera => own_name.to_owned(),
        };
        let mut floating = el()
            .key(FLOATING_VIDEO_KEY)
            .pin(Some(x), Some(y), None, None)
            .size(width, height)
            .radius(radius)
            .clip_rounded(radius)
            .fill(ink.letterbox)
            .hover_group()
            // No opacity entrance: its glass chip would show solid while it faded in.
            .transition(Transition::identity())
            .hover_motion(fade(), fade())
            // The rows under it don't light through it (it takes the pointer itself).
            .on_hover_change_any(|_, _| {})
            .role("region")
            .label(name.clone());
        if let Some(video) = video {
            floating = floating.child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .native_surface(video.surface(), SurfaceFit::Fit)
                    .a11y_hidden(),
            );
        }
        let (chip, close) = floating_marks(&name, tile.kind, &ink, look);
        Some(
            floating
                .child(
                    el().pin(
                        Some(TILE_CHIP_INSET_PT),
                        None,
                        None,
                        Some(TILE_CHIP_INSET_PT),
                    )
                    .child(chip),
                )
                .child(
                    row()
                        .pin(
                            None,
                            Some(TILE_CHIP_INSET_PT),
                            Some(TILE_CHIP_INSET_PT),
                            None,
                        )
                        .gap(TILE_BUTTON_GAP_PT)
                        .group_opacity(0.0, 1.0)
                        .child(full_screen(tile, &ink))
                        .child(close),
                ),
        )
    }
}

/// The floating video's name chip (bottom left) and its ✕ (top right, shown with the pointer).
fn floating_marks(name: &str, kind: VideoKind, ink: &TileInk, look: &Look) -> (El, El) {
    let mark = (kind == VideoKind::Screen).then_some(&SCREEN_SHARE);
    let chip = glass(
        row()
            .h(TILE_CHIP_PT)
            .px(TILE_CHIP_PAD_PT)
            .gap(TILE_CHIP_GAP_PT)
            .center_y()
            .radius(look.radius(TILE_CHIP_RADIUS))
            .children(mark.map(|mark| icon(mark, TILE_CHIP_MARK_PT).color(ink.chip_ink)))
            .child(
                text(name.to_owned())
                    .font(look.font(TYPE_SMALL_MEDIUM))
                    .color(ink.chip_ink)
                    .max_lines(1),
            ),
    )
    .a11y_hidden();
    let close = tint(
        el().key(format!("{FLOATING_VIDEO_KEY}-close"))
            .size(TILE_BUTTON_PT, TILE_BUTTON_PT)
            .radius(TILE_BUTTON_PT / 4.0)
            .center()
            .role("button")
            .label(strings::call_hide_video())
            .focusable(true)
            .press_on_return()
            .on_press(|shell: &mut Shell| shell.call_video_pressed())
            .child(
                icon(&X, TILE_BUTTON_ICON_PT)
                    .color(ink.chip_ink)
                    .a11y_hidden(),
            ),
    );
    (chip, close)
}

/// The floating video's Full screen: the call viewer on its picture.
fn full_screen(tile: TileKey, ink: &TileInk) -> El {
    let key = format!("{FLOATING_VIDEO_KEY}-full-screen");
    let from = key.clone();
    tint(
        el().key(key)
            .size(TILE_BUTTON_PT, TILE_BUTTON_PT)
            .radius(TILE_BUTTON_PT / 4.0)
            .center()
            .role("button")
            .label(strings::call_full_screen())
            .focusable(true)
            .press_on_return()
            .on_press_tx(move |shell: &mut Shell, tx| {
                shell.call_full_screen_pressed(tile, from.clone(), tx);
            })
            .child(
                icon(&FULLSCREEN, TILE_BUTTON_ICON_PT)
                    .color(ink.chip_ink)
                    .a11y_hidden(),
            ),
    )
}

/// The featured picture (`Spotlight::featured`) while it is someone else's video that is on:
/// what the floating video shows, and whether leaving a stage was watching anything.
fn featured_video(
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

/// The 120 ms fade its buttons come and go with (the video cells' own).
fn fade() -> Curve {
    Curve::tween(crate::design::VIDEO_FADE_S, Easing::EASE_OUT)
}
