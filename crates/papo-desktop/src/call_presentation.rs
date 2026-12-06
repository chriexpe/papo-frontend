//! How the client's call shows besides its own stage (`docs/design.md` §17.2, §17.4): picture in
//! picture under the call pill, or the whole stage brought into the conversation you are in
//! (Show the call here), one or the other, never both, both picked in the pill's layout picker;
//! a stage shrunk back to its strip; and Hide chat, which gives the call channel's whole
//! conversation to its video stage.
//!
//! - Leaving the call channel while watching video brings what Voice and video › Leaving the
//!   call's channel says; the video's ✕ hides picture in picture.
//! - Shrinking and Hide chat are the stage's; a shrunk stage receives no video.
//! - The call viewer (§17.7) shows one picture over the window, or everyone (its Grid).
//!
//! Owns these choices, kept per call (a new call starts with none); what the views draw, and so
//! which videos are received, are the shell's (`shell/call_presentation.rs`).

use papo_sdk::{AccountId, CallAttemptId};

use crate::call_spotlight::TileKey;

/// Where the call shows besides its own stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Elsewhere {
    /// Only the pill.
    #[default]
    Pill,
    /// Picture in picture: the floating video under the pill.
    Video,
    /// The stage, in the conversation you are in.
    Here,
}

/// How long the call viewer's controls stay after the pointer stops (§17.7).
pub(crate) const VIEWER_CONTROLS_IDLE_S: f64 = 3.0;

/// The call viewer, while open.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CallViewer {
    /// The picture it shows; `None` for everyone (its Grid).
    pub(crate) tile: Option<TileKey>,
    /// Its layout for this time (`call_arrangement`): the device's choice as it opened, or a
    /// press on a tile in its Grid.
    pub(crate) layout: crate::call_arrangement::CallLayout,
    /// The element it opened from, which gets the keyboard back when it closes.
    pub(crate) from: String,
    /// It took the window full screen itself (F or F11), so closing brings it back; a window
    /// already full screen stays as it was.
    pub(crate) entered_full_screen: bool,
    /// When its controls fade (all but the microphone), on the window's clock; `None` once
    /// faded.
    controls_until_s: Option<f64>,
    /// The keyboard is in its controls: they don't fade under it.
    controls_focused: bool,
}

impl CallViewer {
    /// Whether its controls show whole (else only the microphone does).
    pub(crate) fn controls_shown(&self) -> bool {
        self.controls_until_s.is_some()
    }
}

/// The choices for the client's call.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Presentation {
    call: Option<(AccountId, CallAttemptId)>,
    elsewhere: Elsewhere,
    /// The stage is shrunk back to its strip.
    shrunk: bool,
    /// The voice-only stage is grown from its strip into a room of avatars (§17.12; Christian,
    /// 2026-12-06: inline as the strip, or a grid when extended, nothing fancier).
    voice_grown: bool,
    /// The call channel's chat is hidden: the video stage takes the conversation.
    chat_hidden: bool,
    /// The call viewer, while open.
    viewer: Option<CallViewer>,
    /// Someone else's video was on at the last look (`video_seen`); `None` before the call's
    /// first look, which is a baseline (joining, reconnecting), never a start.
    video_on: Option<bool>,
}

impl Presentation {
    /// The client's call is `call`: a new one starts with the pill only, the stage as large as
    /// its video and the chat shown.
    /// Returns the call viewer a new call closed, to leave its full screen.
    pub(crate) fn observe(
        &mut self,
        call: Option<(AccountId, CallAttemptId)>,
    ) -> Option<CallViewer> {
        if self.call == call {
            return None;
        }
        let closed = self.viewer.take();
        *self = Presentation {
            call,
            ..Presentation::default()
        };
        closed
    }

    /// Where the call shows besides its stage.
    pub(crate) fn elsewhere(&self) -> Elsewhere {
        self.elsewhere
    }

    /// Whether the stage is shrunk to its strip.
    pub(crate) fn shrunk(&self) -> bool {
        self.shrunk
    }

    /// Whether the voice-only stage is grown into its room of avatars.
    pub(crate) fn voice_grown(&self) -> bool {
        self.voice_grown
    }

    /// The voice-only stage's ⌄ (grow it into its room of avatars) or ⌃ (back to the strip).
    pub(crate) fn voice_grow_pressed(&mut self) {
        self.voice_grown = !self.voice_grown;
    }

    /// Whether the call channel's chat is hidden.
    pub(crate) fn chat_hidden(&self) -> bool {
        self.chat_hidden
    }

    /// The video's ✕ (picture in picture shown, or hidden).
    pub(crate) fn video_pressed(&mut self) {
        self.elsewhere = match self.elsewhere {
            Elsewhere::Video => Elsewhere::Pill,
            Elsewhere::Pill | Elsewhere::Here => Elsewhere::Video,
        };
    }

    /// Whether someone else's video is on now (`video`); returns whether it just came on.
    pub(crate) fn video_seen(&mut self, video: bool) -> bool {
        let started = video && self.video_on == Some(false);
        self.video_on = Some(video);
        started
    }

    /// The call shows `place` besides the pill (the view dropdown).
    pub(crate) fn show(&mut self, place: Elsewhere) {
        self.elsewhere = place;
    }

    /// You left the call channel's stage; `watching` says whether it showed video. Watching,
    /// the call shows `follows` (the person's setting: the floating video, the stage here, or
    /// only the pill); a place you chose stays where you put it.
    pub(crate) fn left_stage(&mut self, watching: bool, follows: Elsewhere) {
        if watching && self.elsewhere == Elsewhere::Pill {
            self.elsewhere = follows;
        }
    }

    /// The call viewer, while open.
    pub(crate) fn viewer(&self) -> Option<&CallViewer> {
        self.viewer.as_ref()
    }

    /// Opens the viewer on `tile` (or everyone), from the element `from`, at `now_s`: its
    /// controls show.
    pub(crate) fn open_viewer(
        &mut self,
        tile: Option<TileKey>,
        layout: crate::call_arrangement::CallLayout,
        from: String,
        now_s: f64,
    ) {
        // A picture asked for is shown, whatever Grid was saved.
        let layout = if tile.is_some() && layout == crate::call_arrangement::CallLayout::Grid {
            crate::call_arrangement::CallLayout::Automatic
        } else {
            layout
        };
        self.viewer = Some(CallViewer {
            tile,
            layout,
            from,
            entered_full_screen: false,
            controls_until_s: Some(now_s + VIEWER_CONTROLS_IDLE_S),
            controls_focused: false,
        });
    }

    /// The pointer moved, or a key was pressed, in the viewer at `now_s`: its controls show
    /// again. Returns whether they had faded.
    pub(crate) fn viewer_stirred(&mut self, now_s: f64) -> bool {
        let Some(viewer) = self.viewer.as_mut() else {
            return false;
        };
        let faded = viewer.controls_until_s.is_none();
        viewer.controls_until_s = Some(now_s + VIEWER_CONTROLS_IDLE_S);
        faded
    }

    /// The window's clock reached `now_s`: the viewer's controls fade if the pointer has been
    /// still long enough. Returns whether they faded now, and when to look again if not.
    pub(crate) fn viewer_rest(&mut self, now_s: f64) -> (bool, Option<f64>) {
        let Some(viewer) = self.viewer.as_mut() else {
            return (false, None);
        };
        match viewer.controls_until_s {
            // Under the keyboard they stay; leaving them starts the wait again.
            Some(_) if viewer.controls_focused => (false, None),
            Some(until_s) if until_s <= now_s => {
                viewer.controls_until_s = None;
                (true, None)
            }
            until_s => (false, until_s),
        }
    }

    /// The viewer shows `tile`, or everyone (its Grid). A tile pressed while it shows the Grid
    /// takes the picture, arranged as the room suits.
    pub(crate) fn view(&mut self, tile: Option<TileKey>) {
        if let Some(viewer) = self.viewer.as_mut() {
            if tile.is_some() && viewer.layout == crate::call_arrangement::CallLayout::Grid {
                viewer.layout = crate::call_arrangement::CallLayout::Automatic;
            }
            viewer.tile = tile;
        }
    }

    /// The viewer's layout chosen from its dropdown.
    pub(crate) fn viewer_layout(&mut self, layout: crate::call_arrangement::CallLayout) {
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.layout = layout;
        }
    }

    /// The viewer took the window full screen (`true`), or brought it back.
    pub(crate) fn set_viewer_full_screen(&mut self, entered: bool) {
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.entered_full_screen = entered;
        }
    }

    /// The keyboard came into the viewer's controls, or left them: they don't fade under it.
    pub(crate) fn viewer_controls_focused(&mut self, focused: bool, now_s: f64) {
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.controls_focused = focused;
            viewer.controls_until_s = Some(now_s + VIEWER_CONTROLS_IDLE_S);
        }
    }

    /// The viewer's picture left the stage (a share stopped, its person left): it shows
    /// everyone (its layout says Grid), and doesn't jump back if the picture returns.
    pub(crate) fn viewer_lost(&mut self, on_stage: &[TileKey]) {
        if let Some(viewer) = self.viewer.as_mut()
            && viewer.tile.is_some_and(|tile| !on_stage.contains(&tile))
        {
            viewer.tile = None;
            viewer.layout = crate::call_arrangement::CallLayout::Grid;
        }
    }

    /// Closes the viewer; what it was, to leave full screen and give the keyboard back.
    pub(crate) fn close_viewer(&mut self) -> Option<CallViewer> {
        self.viewer.take()
    }

    /// The stage's shrink (⌃) or its grow back.
    pub(crate) fn shrink_pressed(&mut self) {
        self.shrunk = !self.shrunk;
        if self.shrunk {
            self.chat_hidden = false;
        }
    }

    /// Hide chat, or Show chat.
    pub(crate) fn chat_pressed(&mut self) {
        self.chat_hidden = !self.chat_hidden;
    }

    /// The chat shows again (the video stage went away).
    pub(crate) fn show_chat(&mut self) {
        self.chat_hidden = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::fixtures::me;
    use crate::call_arrangement::CallLayout;

    fn call(attempt: u64) -> (AccountId, CallAttemptId) {
        (me(), CallAttemptId::from_raw(attempt))
    }

    #[test]
    fn video_and_the_stage_here_are_one_or_the_other() {
        let mut shown = Presentation::default();
        shown.observe(Some(call(1)));
        shown.video_pressed();
        assert_eq!(shown.elsewhere(), Elsewhere::Video);
        shown.show(Elsewhere::Here);
        assert_eq!(shown.elsewhere(), Elsewhere::Here, "Here hides the video");
        shown.video_pressed();
        assert_eq!(shown.elsewhere(), Elsewhere::Video, "Video swaps back");
        shown.video_pressed();
        assert_eq!(shown.elsewhere(), Elsewhere::Pill);
    }

    #[test]
    fn the_video_follows_you_off_a_stage_you_were_watching() {
        let mut shown = Presentation::default();
        shown.observe(Some(call(1)));
        shown.left_stage(false, Elsewhere::Video);
        assert_eq!(
            shown.elsewhere(),
            Elsewhere::Pill,
            "voice only: nothing follows"
        );
        shown.left_stage(true, Elsewhere::Video);
        assert_eq!(shown.elsewhere(), Elsewhere::Video);
        shown.show(Elsewhere::Here);
        shown.left_stage(true, Elsewhere::Video);
        assert_eq!(shown.elsewhere(), Elsewhere::Here, "your choice stays");
    }

    #[test]
    fn a_new_call_starts_over() {
        let mut shown = Presentation::default();
        shown.observe(Some(call(1)));
        shown.video_pressed();
        shown.shrink_pressed();
        assert_eq!(shown.observe(Some(call(2))), None);
        assert_eq!(
            shown,
            Presentation {
                call: Some(call(2)),
                ..Presentation::default()
            }
        );
    }

    #[test]
    fn shrinking_gives_the_chat_back() {
        let mut shown = Presentation::default();
        shown.chat_pressed();
        assert!(shown.chat_hidden());
        shown.shrink_pressed();
        assert!(shown.shrunk() && !shown.chat_hidden());
    }

    #[test]
    fn the_viewer_s_controls_fade_after_a_still_pointer_and_come_back_with_it() {
        let mut shown = Presentation::default();
        shown.observe(Some(call(1)));
        shown.open_viewer(None, CallLayout::default(), "from".to_owned(), 10.0);
        assert_eq!(shown.viewer_rest(12.0), (false, Some(13.0)));
        assert_eq!(shown.viewer_rest(13.0), (true, None));
        assert!(!shown.viewer().is_some_and(CallViewer::controls_shown));
        assert!(shown.viewer_stirred(20.0), "they come back");
        assert!(shown.viewer().is_some_and(CallViewer::controls_shown));
        assert!(!shown.viewer_stirred(21.0));
        assert_eq!(shown.viewer_rest(23.5), (false, Some(24.0)));
    }

    #[test]
    fn a_new_call_closes_the_viewer_and_says_so() {
        let mut shown = Presentation::default();
        shown.observe(Some(call(1)));
        shown.open_viewer(None, CallLayout::default(), "from".to_owned(), 0.0);
        shown.set_viewer_full_screen(true);
        let closed = shown.observe(None).expect("the viewer it closed");
        assert!(closed.entered_full_screen);
        assert!(shown.viewer().is_none());
    }

    #[test]
    fn the_viewer_s_controls_stay_under_the_keyboard() {
        let mut shown = Presentation::default();
        shown.observe(Some(call(1)));
        shown.open_viewer(None, CallLayout::default(), "from".to_owned(), 0.0);
        shown.viewer_controls_focused(true, 0.0);
        assert_eq!(shown.viewer_rest(100.0), (false, None));
        shown.viewer_controls_focused(false, 100.0);
        assert_eq!(shown.viewer_rest(103.0), (true, None));
    }

    #[test]
    fn a_viewed_picture_that_leaves_gives_the_grid_for_good() {
        let mut shown = Presentation::default();
        shown.observe(Some(call(1)));
        let screen = TileKey::screen(crate::call::fixtures::user(2));
        shown.open_viewer(Some(screen), CallLayout::default(), "from".to_owned(), 0.0);
        shown.viewer_lost(&[screen]);
        assert_eq!(shown.viewer().and_then(|viewer| viewer.tile), Some(screen));
        shown.viewer_lost(&[]);
        assert_eq!(shown.viewer().and_then(|viewer| viewer.tile), None);
    }

    #[test]
    fn a_picture_asked_for_is_shown_whatever_grid_was_saved() {
        let mut shown = Presentation::default();
        shown.observe(Some(call(1)));
        let tile = TileKey::camera(crate::call::fixtures::user(2));
        shown.open_viewer(Some(tile), CallLayout::Grid, "from".to_owned(), 0.0);
        let viewer = shown.viewer().expect("open");
        assert_eq!(
            (viewer.tile, viewer.layout),
            (Some(tile), CallLayout::Automatic)
        );
    }
}
