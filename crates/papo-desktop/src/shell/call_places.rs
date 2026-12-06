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

use rune::Tx;

use super::Shell;
use crate::call_arrangement::CallLayout;
use crate::call_layout::Room;
use crate::call_layouts::LayoutSurface;
use crate::call_places::{Input, Placement};
use crate::call_scene::Surface;
use crate::call_spotlight::on_stage;
use crate::call_stage::video::tile_room;

impl Shell {
    /// The window's poll: places the surfaces drawn (a room measured since, a held reading or
    /// a swap come due), follows their videos when that changed them, and wakes for their next
    /// change. Returns whether a placement changed.
    pub(super) fn poll_call_places(&mut self, tx: &mut Tx) -> bool {
        let before = self.placements();
        let due = self.place_calls();
        if let Some(due) = due {
            tx.wake_after(due.saturating_duration_since((self.instants)()));
        }
        let changed = before != self.placements();
        if changed {
            // Video is received for the tiles placed, and only for them.
            self.follow_call_videos();
        }
        changed
    }

    /// Places the stage and the viewer now; returns when their places next change by
    /// themselves.
    pub(super) fn place_calls(&mut self) -> Option<Instant> {
        let now = (self.instants)();
        [self.place_stage(now), self.place_viewer(now)]
            .into_iter()
            .flatten()
            .min()
    }

    fn placements(&self) -> (Option<Placement>, Option<Placement>) {
        (
            self.calls.places.stage.placed().cloned(),
            self.calls.places.viewer.placed().cloned(),
        )
    }

    /// Places the client's call's video stage while it is drawn whole; else forgets it.
    fn place_stage(&mut self, now: Instant) -> Option<Instant> {
        let drawn = self.drawn_stage().filter(|_| self.client_stage_drawn());
        let active = self.call.active();
        let (Some(drawn), Some(active)) = (drawn, active) else {
            self.calls.places.stage.forget();
            return None;
        };
        let stage = self.call.stage(active.account, active.channel);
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
        // Only the stage's spacing is read: any theme gives the same height.
        let look = self.look(false);
        let chat_hidden = !drawn.here && self.call_chat_hidden_here();
        let height_pt = self.stage_height_pt(drawn, chat_hidden, &look);
        let room = tile_room(self.calls.stage_widths.stage, height_pt, drawn.here);
        let surface = if drawn.here {
            Surface::Here
        } else {
            Surface::of_channel(room)
        };
        let people = stage.people();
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
        let input = Input {
            surface,
            room,
            people,
            chosen,
            pinned,
            featured,
            received: crate::call_engine::received_videos(),
        };
        self.calls
            .places
            .stage
            .place(&input, self.call.talkers(), now)
    }

    /// Places the call viewer while it draws tiles (its Grid, or a picture with people beside
    /// or below); Picture alone draws its own.
    fn place_viewer(&mut self, now: Instant) -> Option<Instant> {
        let viewer = self.calls.presentation.viewer();
        let active = self.call.active();
        let (Some(viewer), Some(active)) = (viewer, active) else {
            self.calls.places.viewer.forget();
            return None;
        };
        let stage = self.call.stage(active.account, active.channel);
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
        };
        self.calls
            .places
            .viewer
            .place(&input, self.call.talkers(), now)
    }
}
