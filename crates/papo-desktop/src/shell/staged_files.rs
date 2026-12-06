//! Reading staged files back for the tray (`docs/design.md` §14.2): a
//! stored draft's tiles after a switch or a relaunch, what the SDK's
//! inspection says of each staged file (its size, whether it can be
//! anonymized), and each picture tile's thumbnail, decoded by Rune at tile
//! size. All of it off the UI thread.
//!
//! Owns reading through `open_staged` and `inspect_attachment`; the tiles are
//! the composer's.

use std::io::Read;

use papo_sdk::{
    AttachmentEdit, AttachmentInspection, AvError, ImageError, OutgoingAttachment, OutgoingError,
    Session, StagedAttachment,
};

use super::Shell;
use super::editing::{Target, draw_if_needed};
use crate::attaching::{self, HEAD_BYTES, Refused, THUMBNAIL_SOURCE_MAX_BYTES};
use crate::composer::tray::{Inspection, Tile, TileId, TileKind, TileSource};
use crate::notice::Refusal;
use crate::timeline::TimelineKey;

/// The side a tile's picture is decoded to fit, in points: twice the tile,
/// so a picture up to 2 : 1 still covers the 72 pt square it is cropped to.
const TILE_DECODE_PT: f32 = 144.0;

/// A stored draft's file, read back for its tile.
pub(crate) struct Restored {
    name: String,
    staged: StagedAttachment,
    kind: TileKind,
    edit: AttachmentEdit,
}

impl Shell {
    /// A tile for a stored draft's file, with a fresh identity.
    pub(super) fn restored_tile(&mut self, file: Restored) -> Tile {
        Tile {
            id: self.composer.next_tile_id(),
            name: file.name,
            size_bytes: Some(file.staged.size_bytes()),
            kind: file.kind,
            source: TileSource::Staged(file.staged),
            thumbnail: None,
            video: None,
            inspection: Inspection::Pending,
            edit: file.edit,
            typed_name: None,
            prepared: None,
        }
    }

    /// Reads `files` in `key`'s tray back from staging: what the SDK's
    /// inspection says of each, and, where `thumbnail` says, its picture
    /// decoded at tile size.
    pub(super) fn read_staged_tiles(&mut self, key: TimelineKey, files: Vec<StagedRead>) {
        let (Some(sdk), Some(images)) = (self.sdk.clone(), self.images.clone()) else {
            return;
        };
        let scale = self.scale;
        let engine = self.videos.engine();
        let video_box_px = self.video_probe_box_px();
        for file in files {
            let engine = std::sync::Arc::clone(&engine);
            let updates = sdk.updates();
            let images = std::sync::Arc::clone(&images);
            sdk.run(move |client| async move {
                let Ok(session) = client.session(key.account) else {
                    return;
                };
                let inspected = session.outgoing().inspect_attachment(&file.staged).await;
                let inspection = inspection_of(&inspected);
                let thumbnail = if file.thumbnail {
                    read_staged(&session, &file.staged, THUMBNAIL_SOURCE_MAX_BYTES)
                        .await
                        .map(|bytes| images.load_scaled(bytes, TILE_DECODE_PT, scale))
                } else {
                    None
                };
                let video = if file.video {
                    super::videos::read_local_video(&session, &file.staged, engine, video_box_px)
                        .await
                } else {
                    None
                };
                updates.send_tx(move |shell, tx| {
                    // Read from this file: the tile must still hold it.
                    let same_file = shell
                        .composer
                        .tile(key, file.id)
                        .is_some_and(|tile| tile.staged() == Some(&file.staged));
                    if !same_file {
                        return false;
                    }
                    if let Some(video) = video {
                        shell.composer.tile_video(key, file.id, video);
                    }
                    shell.tile_read(key, file.id, inspection, thumbnail, tx)
                });
            });
        }
    }

    /// Tile `id` of `key`'s tray was read back: what the SDK said of it,
    /// and its thumbnail. An image the SDK cannot clean goes while
    /// Anonymize is on, with a notice: it would be refused at Send.
    pub(in crate::shell) fn tile_read(
        &mut self,
        key: TimelineKey,
        id: TileId,
        inspection: Inspection,
        thumbnail: Option<rune::Image>,
        tx: &mut rune::Tx,
    ) -> bool {
        if let Some(thumbnail) = thumbnail {
            self.composer.tile_thumbnail(key, id, thumbnail);
        }
        let Some(tile) = self.composer.tile_inspected(key, id, inspection) else {
            return false;
        };
        if tile.refused_anonymized() {
            let name = tile.name.clone();
            self.take_tile_out(key, id, tx);
            self.refuse(Refusal::Attach(Refused::CannotAnonymize { name }), tx);
            return true;
        }
        // The standing Automatic of a new video goes when the SDK can't export the file
        // (a video in a container it doesn't cut): it would only fail.
        if matches!(
            tile.edit.size,
            papo_sdk::SizeChoice::Automatic {
                only_if_large: true
            }
        ) && !matches!(tile.inspection, Inspection::CleanableMedia { .. })
        {
            let (name, edit) = (
                tile.name.clone(),
                AttachmentEdit {
                    size: papo_sdk::SizeChoice::Original,
                    ..tile.edit
                },
            );
            let effects = self.composer.tile_edited(key, id, name, edit);
            self.run_composer(effects, Some(tx));
        }
        // An editor already open on this tile learns what the file is.
        self.editor_inspected_media(key, id);
        // A restored draft's trim is written again, as at its Save.
        self.prepare_tile(key, id);
        true
    }

    /// Tile `id` of `key`'s tray was inspected: an editor open on it is told.
    pub(super) fn editor_inspected_media(&mut self, key: TimelineKey, id: TileId) {
        let Some(tile) = self.composer.tile(key, id) else {
            return;
        };
        let (cleanable, trimming) = (tile.cleanable(), tile.trimming());
        let audio = tile.kind == TileKind::Audio;
        let Some(open) = self.editor.as_mut().filter(|open| {
            matches!(open.target, Target::Tile { key: open_key, id: open_id }
                if open_key == key && open_id == id)
        }) else {
            return;
        };
        open.editor
            .media_inspected(cleanable, trimming.filter(|_| audio));
        draw_if_needed(&mut open.editor);
    }

    /// A pasted picture's bytes, already in memory: decoded at tile size
    /// off the UI thread.
    pub(super) fn decode_pasted(&mut self, key: TimelineKey, id: TileId, png: Vec<u8>) {
        let (Some(sdk), Some(images)) = (self.sdk.clone(), self.images.clone()) else {
            return;
        };
        let scale = self.scale;
        let updates = sdk.updates();
        sdk.run(move |_client| async move {
            let thumbnail = images.load_scaled(png, TILE_DECODE_PT, scale);
            updates.send(move |shell| shell.composer.tile_thumbnail(key, id, thumbnail));
        });
    }
}

/// A staged tile to read back.
pub(super) struct StagedRead {
    pub(super) id: TileId,
    pub(super) staged: StagedAttachment,
    /// It draws a picture, and its thumbnail is still to decode.
    pub(super) thumbnail: bool,
    /// It is a video not read yet: its first frame, length and size.
    pub(super) video: bool,
}

/// What an inspection's outcome says of the file. A failure that is not
/// the file's (storage, the account) says nothing: the SDK decides at
/// Send.
fn inspection_of(inspected: &Result<AttachmentInspection, OutgoingError>) -> Inspection {
    match inspected {
        Ok(AttachmentInspection::Image(info)) => Inspection::Cleanable {
            width: info.width,
            height: info.height,
            animated: info.animated,
        },
        Ok(AttachmentInspection::Media(info)) => Inspection::CleanableMedia {
            trimming: info.trimming,
        },
        // Reading the file failed: that says nothing of the file.
        Err(
            OutgoingError::Image(ImageError::Source(_)) | OutgoingError::Media(AvError::Source(_)),
        ) => Inspection::Pending,
        Err(OutgoingError::Image(_) | OutgoingError::Media(_)) => Inspection::Uncleanable,
        Ok(_) => Inspection::Other,
        Err(_) => Inspection::Pending,
    }
}

/// Reads a stored draft's files back for their tiles: each staged file's
/// kind from its first bytes. A file the SDK no longer has is left out.
pub(super) async fn restored_files(
    session: &Session,
    attachments: Vec<OutgoingAttachment>,
) -> Vec<Restored> {
    let mut restored = Vec::new();
    for attachment in attachments {
        let Some(staged) = attachment.staged().cloned() else {
            continue;
        };
        let Some(head) = read_staged(session, &staged, HEAD_BYTES as u64).await else {
            log::warn!("a draft's file could not be read back");
            continue;
        };
        restored.push(Restored {
            kind: attaching::kind_of(&head, staged.size_bytes(), &attachment.filename),
            edit: *attachment.edit(),
            name: attachment.filename,
            staged,
        });
    }
    restored
}

/// The staged tiles among `tiles`, to read back.
pub(super) fn staged_reads(tiles: &[Tile]) -> Vec<StagedRead> {
    tiles.iter().filter_map(StagedRead::of).collect()
}

impl StagedRead {
    /// What `tile` still needs read; none while it copies.
    pub(super) fn of(tile: &Tile) -> Option<StagedRead> {
        tile.staged().map(|staged| StagedRead {
            id: tile.id,
            staged: staged.clone(),
            thumbnail: matches!(tile.kind, TileKind::Image | TileKind::Gif)
                && tile.thumbnail.is_none(),
            video: tile.kind == TileKind::Video && tile.video.is_none(),
        })
    }
}

/// Up to `limit` bytes of a staged file, read on a blocking worker; none
/// when it cannot be opened or read.
pub(super) async fn read_staged(
    session: &Session,
    staged: &StagedAttachment,
    limit: u64,
) -> Option<Vec<u8>> {
    let file = session.outgoing().open_staged(staged).await.ok()?;
    tokio::task::spawn_blocking(move || {
        let mut bytes = Vec::new();
        file.take(limit).read_to_end(&mut bytes).ok().map(|_| bytes)
    })
    .await
    .ok()
    .flatten()
}

/// `image` once Rune has decoded it, waited for on a blocking worker: a
/// view that picks a picture by whether it is ready is rebuilt when this
/// lands, which a decode finishing on its own doesn't do.
pub(super) async fn decoded(image: rune::Image) -> rune::Image {
    let waiting = image.clone();
    // A failed decode is still an answer: the view checks `error`.
    let _ = tokio::task::spawn_blocking(move || {
        let _ = waiting.wait();
    })
    .await;
    image
}
