//! The shell's side of the call's places (`docs/design.md` §17.12): placing the stage (its
//! channel's, or brought here) and the call viewer from the call, the spotlight, the layout
//! chosen and the room each was last laid out with, once a frame in the window's poll (so a
//! measured room, a post or a pick all come to it, and an idle window places nothing new), and
//! waking for the next change the places foresee (a swap's hold, a quiet voice's place, a held
//! reading).
//!
//! Owns these hooks; the rules are `call_places`' and `call_scene`'s, the views draw what was
//! placed.

use std::time::Instant;

use papo_sdk_ui::Talkers;
use rune::Tx;

use super::Shell;
use crate::call::shown::{Person, Stage};
use crate::call_arrangement::CallLayout;
use crate::call_layout::NO_PICTURE_ASPECT;
use crate::call_layout::Room;
use crate::call_layouts::LayoutSurface;
use crate::call_places::Input;
use crate::call_scene::{Surface, voice_room_fits};
use crate::call_spotlight::{TileKey, on_stage};
use crate::call_stage::video::tile_room;
use crate::call_stage::{strip_fits, strip_of};
use crate::design::Look;

/// The shape `tile` is drawn at, among `people` (`CallVideos::tile_shape`).
fn shape_of(videos: &crate::call_videos::CallVideos, people: &[Person], tile: TileKey) -> f32 {
    people
        .iter()
        .find(|person| person.user == tile.user)
        .map_or(NO_PICTURE_ASPECT, |person| videos.tile_shape(tile, person))
}

impl Shell {
    /// The window's poll: places the surfaces drawn (a room measured since, a held reading or
    /// a swap come due), follows their videos when that changed them, and wakes for their next
    /// change. Returns whether a placement changed.
    pub(super) fn poll_call_places(&mut self, tx: &mut Tx) -> bool {
        let before = self.calls.places.revision();
        let due = self.place_calls();
        if let Some(due) = due {
            tx.wake_after(due.saturating_duration_since((self.instants)()));
        }
        let changed = before != self.calls.places.revision();
        if std::mem::take(&mut self.calls.interest_pending) || changed {
            // Video is received for the tiles placed, and only for them.
            self.follow_placed_videos();
        }
        changed
    }

    /// Places the stage and the viewer now; returns when their places next change by
    /// themselves.
    pub(super) fn place_calls(&mut self) -> Option<Instant> {
        let now = (self.instants)();
        // The client's call, read once for every surface it places.
        let call = self
            .call
            .active()
            .map(|active| self.call.stage(active.account, active.channel));
        // Only the stage's spacing is read: any theme gives the same height.
        let look = self.look(false);
        [
            self.place_stage(call.as_ref(), &look, now),
            self.place_viewer(call.as_ref(), now),
            self.place_strip(call.as_ref(), now),
            self.place_voice_room(call.as_ref(), &look, now),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Places the strip of the stage drawn, joined or not, while it shows one.
    fn place_strip(&mut self, active: Option<&Stage>, now: Instant) -> Option<Instant> {
        let Some(drawn) = self.drawn_stage() else {
            self.calls.places.strip.forget();
            return None;
        };
        let other;
        let stage = if let Some(active) = active.filter(|_| self.is_client_call(drawn.key)) {
            active
        } else {
            other = self.call.stage(drawn.key.account, drawn.key.channel);
            &other
        };
        let drawn_as = self.stage_state(drawn);
        let shown =
            strip_of(stage, drawn_as).zip(strip_fits(stage, drawn_as, self.calls.stage_widths));
        let Some(((people, _, _), fits)) = shown else {
            self.calls.places.strip.forget();
            return None;
        };
        // A room nobody has talked in yet has no talkers of its own: nobody spoke, all arrived.
        let quiet = Talkers::new();
        let talkers = self
            .call
            .talkers_of(drawn.key.account, drawn.key.channel)
            .unwrap_or(&quiet);
        self.calls.places.strip.place(people, fits, talkers, now)
    }

    /// Places the voice-only stage grown into its room of avatars, while it shows.
    fn place_voice_room(
        &mut self,
        call: Option<&Stage>,
        look: &Look,
        now: Instant,
    ) -> Option<Instant> {
        let (Some(drawn), Some(stage)) = (self.drawn_stage(), call) else {
            self.calls.places.voice.forget();
            return None;
        };
        let grown = self.is_client_call(drawn.key)
            && self.stage_state(drawn).voice_grown
            && !stage.has_video()
            && matches!(stage, Stage::Inside { .. });
        if !grown {
            self.calls.places.voice.forget();
            return None;
        }
        let height_pt = self.stage_height_pt(drawn, stage.people(), false, look);
        let [columns, rows] =
            voice_room_fits(tile_room(self.calls.stage_widths.stage, height_pt, false));
        self.calls
            .places
            .voice
            .place(stage.people(), columns * rows, self.call.talkers(), now)
    }

    /// Places the client's call's video stage while it is drawn whole; else forgets it.
    fn place_stage(&mut self, call: Option<&Stage>, look: &Look, now: Instant) -> Option<Instant> {
        let drawn = self.drawn_stage().filter(|_| self.client_stage_drawn());
        let (Some(drawn), Some(stage)) = (drawn, call) else {
            self.calls.places.stage.forget();
            return None;
        };
        if !stage.has_video() {
            self.calls.places.stage.forget();
            return None;
        }
        // Before its first layout the stage's room isn't known: nothing is placed (nor
        // received) until it is, a frame later.
        if self.calls.stage_widths.stage.is_none() {
            self.calls.places.stage.forget();
            return None;
        }
        let chat_hidden = !drawn.here && self.call_chat_hidden_here();
        let height_pt = self.stage_height_pt(drawn, stage.people(), chat_hidden, look);
        let room = tile_room(self.calls.stage_widths.stage, height_pt, drawn.here);
        let surface = if drawn.here {
            Surface::Here
        } else {
            Surface::of_channel(room)
        };
        let people = stage.people();
        let (chosen, pinned, featured) = self.stage_pictures(people);
        let input = Input {
            surface,
            room,
            people,
            chosen,
            pinned,
            featured,
            received: crate::call_engine::received_videos(),
            shape_of: &|tile| shape_of(&self.calls.videos, people, tile),
        };
        self.calls
            .places
            .stage
            .place(&input, self.call.talkers(), now)
    }

    /// The stage's layout chosen, the picture pinned on it (by hand, or the newest share's;
    /// by hand only in the Grid), and the one featured (the speaker's) unless Show everyone was
    /// the last choice: what its placement and its growth start from.
    pub(super) fn stage_pictures(
        &self,
        people: &[Person],
    ) -> (CallLayout, Option<TileKey>, Option<TileKey>) {
        let tiles = on_stage(people);
        let chosen = self.calls.layouts.get(LayoutSurface::Stage);
        let spotlight = &self.calls.spotlight;
        let pinned = if chosen == CallLayout::Grid {
            spotlight.by_hand(&tiles)
        } else {
            spotlight.spotlit(&tiles)
        };
        let featured = (!spotlight.everyone_chosen())
            .then(|| spotlight.featured(&tiles))
            .flatten();
        (chosen, pinned, featured)
    }

    /// Places the call viewer while it draws tiles (its Grid, or a picture with people beside
    /// or below); Picture alone draws its own.
    fn place_viewer(&mut self, call: Option<&Stage>, now: Instant) -> Option<Instant> {
        let viewer = self.calls.presentation.viewer();
        let (Some(viewer), Some(stage)) = (viewer, call) else {
            self.calls.places.viewer.forget();
            return None;
        };
        let people = stage.people();
        let picked = viewer.tile.filter(|tile| on_stage(people).contains(tile));
        let chosen = match picked {
            Some(_) => viewer.layout,
            None => CallLayout::Grid,
        };
        if chosen == CallLayout::Alone {
            self.calls.places.viewer.forget();
            return None;
        }
        let [width_pt, height_pt] = self.calls.viewer_room;
        if width_pt < 1.0 || height_pt < 1.0 {
            self.calls.places.viewer.forget();
            return None;
        }
        let input = Input {
            surface: Surface::Viewer,
            room: Room {
                width_pt,
                height_pt,
            },
            people,
            chosen,
            pinned: picked,
            featured: None,
            received: crate::call_engine::received_videos(),
            shape_of: &|tile| shape_of(&self.calls.videos, people, tile),
        };
        self.calls
            .places
            .viewer
            .place(&input, self.call.talkers(), now)
    }
}
