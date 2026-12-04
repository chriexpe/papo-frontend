//! A trimmed tile's file written ahead of Send (`docs/design.md` §14.10,
//! "Save prepares, Send never waits"): the shell starts the SDK's
//! preparation once a staged tile has a trim and none for its edit (after
//! Save, or once a restored draft's file is inspected), and redraws when it
//! ends. The tile holds the only handle: an edit since then replaces it,
//! and dropping it stops the work. Sending is the tile's (`Tile::outgoing`).

use super::Shell;
use crate::composer::tray::TileId;
use crate::timeline::TimelineKey;

impl Shell {
    /// Starts preparing tile `id` of `key`'s tray when it needs it.
    pub(super) fn prepare_tile(&mut self, key: TimelineKey, id: TileId) {
        let Some(tile) = self.composer.tile(key, id) else {
            return;
        };
        if !tile.needs_preparation() {
            return;
        }
        let (Some(staged), edit) = (tile.staged().cloned(), tile.edit) else {
            return;
        };
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            let Ok(session) = client.session(key.account) else {
                return;
            };
            // Refused only for an edit without a trim or another account's file: the
            // tile then goes with its edit, which the SDK applies at Send.
            let Ok(prepared) = session.outgoing().prepare_attachment(staged, edit) else {
                return;
            };
            let ended = prepared.ended();
            updates.send(move |shell| shell.composer.tile_prepared(key, id, prepared));
            ended.await;
            // The ring goes, and the tile says what it sends.
            updates.send(|_shell| true);
        });
    }
}
