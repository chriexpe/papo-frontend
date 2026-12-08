//! Following each tray tile's copy into the SDK's staging (`docs/design.md`
//! §14.2): new tiles joining the tray, a watch per copy that says when it
//! ends, and what ends a watch (the tile removed, its draft gone), so a copy
//! nobody waits for stops.
//!
//! Owns the watches; starting a copy is `attaching`'s, the tray the
//! composer's.

use std::collections::HashMap;

use papo_sdk::{
    Anonymize, AttachmentEdit, MAX_MESSAGE_ATTACHMENT_BYTES, PendingAttachment, StagedAttachment,
    StagingFailure,
};
use rune::Tx;
use tokio::sync::oneshot;

use super::Shell;
use super::staged_files::StagedRead;
use crate::attaching::{self, Offered, Refused};
use crate::composer::attached::Closed;
use crate::composer::tray::Inspection;
use crate::composer::tray::{Tile, TileId, TileKind, TileSource};
use crate::notice::Refusal;
use crate::sdk_bridge::Updates;
use crate::strings;
use crate::timeline::TimelineKey;

/// A copy started for a new tile.
pub(super) struct Started {
    /// The file's name; empty for a pasted picture, named when it joins.
    pub(super) name: String,
    pub(super) size_bytes: u64,
    pub(super) kind: TileKind,
    pub(super) pending: PendingAttachment,
    /// Picture bytes already in memory (a paste), decoded at once.
    pub(super) picture: Option<Vec<u8>>,
}

/// The watch on each copy still running, by tile: dropping a tile's
/// sender ends its watch, which lets go of the copy so it stops.
#[derive(Default)]
pub(crate) struct CopyWatches(HashMap<TileId, oneshot::Sender<()>>);

impl CopyWatches {
    fn add(&mut self, id: TileId) -> oneshot::Receiver<()> {
        let (stop, stopped) = oneshot::channel();
        self.0.insert(id, stop);
        stopped
    }

    fn end(&mut self, id: TileId) {
        self.0.remove(&id);
    }
}

/// Hands copies started for `key` to the shell.
pub(super) fn started_copies(
    updates: &Updates<Shell>,
    key: TimelineKey,
    started: Vec<Started>,
    refused: Option<Refused>,
) {
    if started.is_empty() && refused.is_none() {
        return;
    }
    updates.send_tx(move |shell, tx| shell.copies_started(key, started, refused, tx));
}

impl Shell {
    /// Copies started for `key`'s tray: their tiles join it, each watched
    /// until its copy ends. The tray is checked again (another add may have
    /// filled it meanwhile, or an edit begun), and what no longer fits is
    /// dropped, which stops its copy.
    fn copies_started(
        &mut self,
        key: TimelineKey,
        started: Vec<Started>,
        refused: Option<Refused>,
        tx: &mut Tx,
    ) -> bool {
        // Files read before a recording began there (a chooser's late answer, a paste) wait for
        // it like any other: dropped here, their copies stop.
        if self.records_in(key) {
            self.refuse_closed(Closed::Recording, tx);
            return true;
        }
        let (held, held_bytes) = self.composer.tray_load(key);
        let offered: Vec<Offered> = started
            .iter()
            .map(|file| Offered::File {
                name: file.name.clone(),
                size_bytes: file.size_bytes,
                // The first plan read its head; an oversized file it took is an editable video.
                editable_video: file.kind == TileKind::Video,
            })
            .collect();
        let plan = attaching::plan(&offered, held, held_bytes);
        let refused = refused.or(plan.refused);
        let mut tiles = Vec::new();
        let mut pictures = Vec::new();
        // What the message has left as each tile is added: a compacted video is held to it.
        let mut room = MAX_MESSAGE_ATTACHMENT_BYTES.saturating_sub(held_bytes);
        for (index, file) in started.into_iter().enumerate() {
            if !plan.taken.contains(&index) {
                // Dropped here, its copy stops.
                continue;
            }
            let name = if file.name.is_empty() {
                attaching::pasted_name(strings::attach_pasted_name(), |name| {
                    self.composer.tray_has_name(key, name)
                        || tiles.iter().any(|tile: &Tile| tile.name == name)
                })
            } else {
                file.name
            };
            let id = self.composer.next_tile_id();
            if let Some(png) = file.picture {
                pictures.push((id, png));
            }
            let edit = self.new_tile_edit(&file.kind, file.size_bytes, room);
            room = room.saturating_sub(counted_at_attach(file.size_bytes, &edit));
            tiles.push(Tile {
                id,
                name,
                size_bytes: Some(file.size_bytes),
                kind: file.kind,
                source: TileSource::Copying(file.pending),
                thumbnail: None,
                video: None,
                inspection: Inspection::Pending,
                edit,
                spoiler: false,
                typed_name: None,
                prepared: None,
            });
        }
        let copying: Vec<(TileId, PendingAttachment)> = tiles
            .iter()
            .filter_map(|tile| tile.copying().map(|pending| (tile.id, pending.clone())))
            .collect();
        match self.composer.attach(key, tiles) {
            Ok(effects) => {
                self.run_composer(effects, Some(tx));
                for (id, pending) in copying {
                    self.watch_copy(key, id, pending);
                }
                for (id, png) in pictures {
                    self.decode_pasted(key, id, png);
                }
            }
            // An edit began while the files were read: nothing is taken.
            Err(closed) => {
                self.refuse_closed(closed, tx);
                return true;
            }
        }
        if let Some(refused) = refused {
            self.refuse(Refusal::Attach(refused), tx);
        }
        true
    }

    /// Waits for the copy of tile `id` to end, until the tile goes. A
    /// copy already over answers at once.
    pub(super) fn watch_copy(&mut self, key: TimelineKey, id: TileId, pending: PendingAttachment) {
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let stopped = self.copy_watches.add(id);
        let updates = sdk.updates();
        sdk.run(move |_client| async move {
            let ended = tokio::select! {
                ended = pending.staged() => ended,
                // The tile went: its copy is not waited for, and this
                // handle goes with the watch so the copy can stop.
                _ = stopped => return,
            };
            drop(pending);
            updates.send_tx(move |shell, tx| shell.copy_ended(key, id, ended, tx));
        });
    }

    /// Tiles a refused send put back in `key`'s tray: the ones still
    /// copying are watched again (their watch ended when Send took them).
    pub(super) fn watch_returned(&mut self, key: TimelineKey, tiles: &[Tile]) {
        for tile in tiles {
            if let Some(pending) = tile.copying() {
                self.watch_copy(key, tile.id, pending.clone());
            }
        }
    }

    /// Ends the watches of tiles no draft holds any more (an account
    /// removed with its drafts), so their copies stop.
    pub(super) fn forget_lost_copies(&mut self) {
        let held = self.composer.all_tile_ids();
        self.copy_watches.0.retain(|id, _| held.contains(id));
    }

    /// The copy of tile `id` ended: the tile is ready, or it leaves the
    /// tray and the notice says why.
    fn copy_ended(
        &mut self,
        key: TimelineKey,
        id: TileId,
        ended: Result<StagedAttachment, StagingFailure>,
        tx: &mut Tx,
    ) -> bool {
        self.copy_watches.end(id);
        let Some(tile) = self.composer.tile(key, id) else {
            // Sent meanwhile, or removed: the message holds the copy now.
            return false;
        };
        let name = tile.name.clone();
        match ended {
            Ok(staged) => {
                let effects = self.composer.tile_staged(key, id, staged);
                self.run_composer(effects, Some(tx));
                let read = self.composer.tile(key, id).and_then(StagedRead::of);
                self.read_staged_tiles(key, read.into_iter().collect());
            }
            Err(failure) => {
                self.take_tile_out(key, id, tx);
                match failure {
                    StagingFailure::TooLarge => {
                        self.refuse(Refusal::Attach(Refused::TooLarge { name }), tx);
                    }
                    StagingFailure::Budget => {
                        self.refuse(Refusal::Attach(Refused::StorageBudget), tx);
                    }
                    StagingFailure::Cancelled => {}
                    _ => self.refuse(Refusal::Attach(Refused::Unreadable { name }), tx),
                }
            }
        }
        true
    }

    /// A new tile's edit: [`Self::new_attachment_edit`], and for a video the size Compact
    /// videos gives it, held to `room_bytes` (what the message has left before it) and the
    /// attachment limit. One over the limit is then prepared to fit, when there is room worth
    /// fitting it into; else it waits for a trim or a size. The SDK sends a file it can't
    /// export unchanged.
    fn new_tile_edit(&self, kind: &TileKind, size_bytes: u64, room_bytes: u64) -> AttachmentEdit {
        let edit = self.new_attachment_edit();
        let room = room_bytes.min(papo_sdk::MAX_ATTACHMENT_BYTES);
        let oversized = size_bytes > papo_sdk::MAX_ATTACHMENT_BYTES;
        if *kind != TileKind::Video || oversized && room < MIN_FIT_ROOM_BYTES {
            return edit;
        }
        match self.conversations.settings().compact_videos.size(room) {
            Some(size) => AttachmentEdit { size, ..edit },
            None => edit,
        }
    }

    /// The edit a new attachment starts with: Anonymize where the SDK can
    /// clean the file, when "Anonymize new attachments" is on.
    pub(in crate::shell) fn new_attachment_edit(&self) -> AttachmentEdit {
        let anonymize = if self.general.settings().anonymize_new {
            Anonymize::WhereSupported
        } else {
            Anonymize::Off
        };
        AttachmentEdit {
            anonymize,
            ..AttachmentEdit::default()
        }
    }

    /// ✕ on a tile, Delete or Backspace, or the menu's Remove: the tile goes
    /// at once (§14.2: nothing asks, attaching again is the undo). Returns
    /// the tile now in its place, for the keyboard focus.
    pub(crate) fn remove_tile(&mut self, id: TileId, tx: &mut Tx) -> Option<TileId> {
        let key = self.composer.shown()?.0;
        self.take_tile_out(key, id, tx)
    }

    /// Takes tile `id` out of `key`'s tray: its copy stops, the draft is
    /// saved, and the keyboard, if it was on it, moves to the tile now in
    /// its place.
    pub(super) fn take_tile_out(
        &mut self,
        key: TimelineKey,
        id: TileId,
        tx: &mut Tx,
    ) -> Option<TileId> {
        self.copy_watches.end(id);
        self.tile_left(id);
        let (next, effects) = self.composer.detach(key, id);
        self.run_composer(effects, Some(tx));
        if self.tray_ui.current == Some(id) {
            self.tray_ui.current = next;
        }
        let shown = self.composer.shown().map(|(_, draft)| draft.tray.ids());
        self.tray_ui.retain(&shown.unwrap_or_default());
        next
    }
}

#[cfg(test)]
impl Shell {
    /// Copies joining `key`'s tray as a chooser's late answer would, with no files: what the
    /// gate in front of the tray does.
    pub(crate) fn copies_started_for_test(&mut self, key: TimelineKey, tx: &mut Tx) -> bool {
        self.copies_started(key, Vec::new(), None, tx)
    }
}

/// The least room an oversized video is prepared to fit into on its own, in bytes: under it a
/// fit would only fail, so it waits for the sender's trim or size.
const MIN_FIT_ROOM_BYTES: u64 = 1 << 20;

/// What a tile just attached holds of its message's room: its size, or for an oversized video
/// its ceiling (none without one: it can't be sent until edited).
fn counted_at_attach(size_bytes: u64, edit: &AttachmentEdit) -> u64 {
    if size_bytes <= papo_sdk::MAX_ATTACHMENT_BYTES {
        return size_bytes;
    }
    match edit.size {
        papo_sdk::SizeChoice::Automatic { max_bytes, .. }
        | papo_sdk::SizeChoice::Smaller { max_bytes } => max_bytes,
        _ => 0,
    }
}
