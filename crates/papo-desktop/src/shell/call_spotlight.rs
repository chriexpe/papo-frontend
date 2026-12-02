//! The shell's side of the stage's spotlight (`docs/design.md` §17.2): a press on a tile, and the
//! selection kept in step with the client's call.
//!
//! Owns these hooks; the rules are `call_spotlight`'s, the tiles `call_stage`'s.

use super::Shell;
use crate::call_spotlight::{TileKey, on_stage};

impl Shell {
    /// A press on a tile, or Enter or Space on it, or its Spotlight / Show everyone: spotlights
    /// it, or puts everyone back from the spotlit one.
    pub(crate) fn call_tile_pressed(&mut self, tile: TileKey) {
        let Some(key) = self.shown_call_channel() else {
            return;
        };
        let stage = self.call.stage(key.account, key.channel);
        self.calls
            .spotlight
            .pressed(tile, &on_stage(stage.people()));
    }

    /// The spotlight follows the client's call: a new call starts in the grid, the newest share
    /// is known, and a tile that left is forgotten.
    pub(super) fn spotlight_follows_call(&mut self) {
        let Some(active) = self.call.active() else {
            self.calls.spotlight.observe(None, &[]);
            return;
        };
        let call = Some((active.account, active.attempt));
        let stage = self.call.stage(active.account, active.channel);
        self.calls.spotlight.observe(call, stage.people());
    }
}
