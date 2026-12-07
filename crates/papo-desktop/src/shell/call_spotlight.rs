//! The shell's side of the stage's spotlight (`docs/design.md` §17.2): a press on a tile, and the
//! selection kept in step with the client's call.
//!
//! Owns these hooks; the rules are `call_spotlight`'s, the tiles `call_stage`'s.

use rune::Tx;

use super::Shell;
use crate::call_spotlight::{TileKey, on_stage};

impl Shell {
    /// A press on a tile, or Enter or Space on it, or its Spotlight / Show everyone: spotlights
    /// it, or puts everyone back from the spotlit one; in the call viewer, shows it alone.
    pub(crate) fn call_tile_pressed(&mut self, tile: TileKey) {
        // In the call viewer's Grid, a tile is shown alone.
        if self.calls.presentation.viewer().is_some() {
            self.calls.presentation.view(Some(tile));
            self.follow_call_videos();
            return;
        }
        let Some(drawn) = self.drawn_stage() else {
            return;
        };
        // What shows spotlit is what a press toggles.
        let spotlit = self.displayed_spotlit(drawn);
        let stage = self.call.stage(drawn.key.account, drawn.key.channel);
        let tiles = on_stage(stage.people());
        if spotlit == Some(tile) {
            self.calls.spotlight.everyone();
        } else {
            self.calls.spotlight.pressed(tile, &tiles);
        }
        self.follow_call_videos();
    }

    /// The picture `drawn` shows spotlit: the placed one (Automatic's held reading included:
    /// none in a grid read from the room); before its first placement, the one it would
    /// spotlight.
    pub(super) fn displayed_spotlit(
        &self,
        drawn: super::call_stage_view::DrawnStage,
    ) -> Option<TileKey> {
        match self.calls.places.stage.placed() {
            Some(placed) if self.is_client_call(drawn.key) => placed.spotlit,
            _ => self.stage_spotlight(drawn).0,
        }
    }

    /// The spotlight follows the client's call: a new call starts over, the newest share and
    /// the speaker are known, and a tile that left is forgotten.
    pub(super) fn spotlight_follows_call(&mut self, tx: &mut Tx) {
        let now = (self.instants)();
        let due = match self.call.active() {
            Some(active) => {
                let call = Some((active.account, active.attempt));
                let stage = self.call.stage(active.account, active.channel);
                self.calls.spotlight.observe(call, stage.people(), now)
            }
            None => self.calls.spotlight.observe(None, &[], now),
        };
        // A speaker waiting their turn is featured when it comes: one timed wake.
        self.calls.speaker_due = due;
        if let Some(due) = due {
            tx.wake_after(due.saturating_duration_since(now));
        }
    }

    /// The window's poll: a speaker whose turn came is featured. Returns whether the
    /// spotlight moved.
    pub(super) fn poll_speaker(&mut self, tx: &mut Tx) -> bool {
        let now = (self.instants)();
        let Some(due) = self.calls.speaker_due else {
            return false;
        };
        // Woken a little early (the window's clock and this one differ): wake again for the
        // rest.
        if due > now {
            tx.wake_after(due - now);
            return false;
        }
        self.spotlight_follows_call(tx);
        self.calls.interest_pending = true;
        true
    }
}
