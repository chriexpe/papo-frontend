//! A trimmed or resized tile's file written ahead of Send (`docs/design.md`
//! §14.10, "Save prepares, Send never waits"): the shell starts the SDK's
//! preparation once a staged tile has a trim or a size and none for its edit
//! (after Save, or once a restored draft's file is inspected), redraws its
//! ring at each step and when it ends, and carries out a failed tile's
//! Try again and Use original. The tile holds the only handle: an edit since
//! then replaces it, and dropping it stops the work. Sending is the tile's
//! (`Tile::outgoing`).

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
            // Each whole percent redraws the ring; the end shows what it sends. The steps
            // keep nothing alive: the tile's handle does, so a changed edit or a removed tile
            // stops the work.
            let mut steps = prepared.steps();
            updates.send(move |shell| shell.composer.tile_prepared(key, id, prepared));
            while steps.next().await {
                updates.send(|_shell| true);
            }
            updates.send(|_shell| true);
        });
    }

    /// A failed tile's Try again: its edit is prepared once more.
    pub(crate) fn retry_tile(&mut self, id: TileId) {
        let Some((key, _)) = self.composer.shown() else {
            return;
        };
        self.composer.tile_retry(key, id);
        self.prepare_tile(key, id);
    }

    /// A failed tile's Use original: its trim and size go, the file goes as it is.
    pub(crate) fn use_original_tile(&mut self, id: TileId, tx: &mut rune::Tx) {
        let Some((key, _)) = self.composer.shown() else {
            return;
        };
        let Some(tile) = self.composer.tile(key, id) else {
            return;
        };
        let (name, edit, spoiler) = (tile.name.clone(), tile.original_edit(), tile.spoiler);
        let effects = self.composer.tile_edited(key, id, name, edit, spoiler);
        self.run_composer(effects, Some(tx));
    }
}
