//! The shell's side of a video in the editor (`docs/design.md` §14.10, the video editor;
//! `Papo-D7d-mock.html`): its facts read by the SDK's exporter (the timeline then snaps to its
//! frames), a muted player drawing the preview and playing only inside the kept part, the
//! thumbnails decoded one by one for the strip, and the cut, Size, Fit and resolution choices.
//! The staged file is read where the demuxer asks, never whole: it may be a gigabyte.
//! Playing and the playhead are `trim_editing`'s; the choices' rules `image_editor::video`'s.

use std::sync::Arc;

use papo_sdk::{
    AccountId, FrameRateChoice, MAX_MESSAGE_ATTACHMENT_BYTES, SizeChoice, StagedAttachment, TrimCut,
};
use rune::{NativeSurface, Tx};

use super::Shell;
use crate::design::{VIDEO_PREVIEW_HEIGHT_PT, VIDEO_THUMBNAILS};
use crate::image_editor::state::DIALOG_WIDTH_PT;
use crate::image_editor::video::VideoChoices;
use crate::menu::{MenuAction, MenuItem, OpenMenu, Placement};
use crate::playback::{PlayerSetup, on_disk};
use crate::strings;
use crate::video_surface::{SurfaceSink, byte_frame};

/// The Size dropdown's element key.
pub(crate) const SIZE_KEY: &str = "editor-size";
/// The Fit ceiling dropdown's element key.
pub(crate) const FIT_KEY: &str = "editor-fit";

/// A Size choice picked in its dropdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SizePick {
    Original,
    Automatic,
    Smaller,
    Fit,
}

impl Shell {
    /// Reads the video of `opening`: its facts (then its choices and the frame grid), a muted
    /// player paused at the kept part's start, and its thumbnails. `room_bytes` is what the
    /// message has left for it.
    pub(super) fn read_for_video(
        &mut self,
        account: AccountId,
        staged: StagedAttachment,
        opening: u64,
        room_bytes: u64,
    ) {
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let engine = self.videos.engine();
        let updates = sdk.updates();
        let scale = self.scale;
        let stop_reading = self.editor.as_ref().map_or_else(
            || Arc::new(std::sync::atomic::AtomicBool::new(true)),
            |open| Arc::clone(&open.media.stop_reading),
        );
        let start_ms = self
            .editor
            .as_ref()
            .and_then(|open| open.editor.saved().edit.trim)
            .map_or(0, |trim| trim.start_us / 1000);
        sdk.run(move |client| async move {
            let Ok(session) = client.session(account) else {
                return;
            };
            let queue = session.outgoing();
            let edit = match queue.inspect_export(&staged).await {
                Ok(inspection) => Some(inspection),
                Err(error) => {
                    log::info!("a video's facts weren't read: {error}");
                    None
                }
            };
            let duration_us = edit.as_ref().map(|inspection| inspection.facts.duration_us);
            updates.send(move |shell| shell.video_inspected(opening, edit, room_bytes));
            // The preview: frames fitted to the stage, drawn as they come.
            let Ok(file) = queue.open_staged(&staged).await else {
                return;
            };
            let Some(bytes) = on_disk(file) else {
                return;
            };
            let surface = NativeSurface::new();
            let box_px = device_px([DIALOG_WIDTH_PT, VIDEO_PREVIEW_HEIGHT_PT], scale);
            let changed: crate::playback::Changed = {
                let updates = updates.clone();
                Arc::new(move || {
                    updates.send(move |shell| shell.trim_player_changed(opening));
                })
            };
            let setup = PlayerSetup {
                frame_px: Some(box_px),
                playing: false,
                start_ms,
                muted: true,
                volume: 1.0,
                looping: false,
            };
            let sink = Arc::new(SurfaceSink::new(surface.clone()));
            let player = engine.open(Arc::clone(&bytes), setup, Some(sink), changed);
            updates.send(move |shell| {
                shell.video_preview_opened(opening, surface)
                    | shell.trim_player_opened(opening, player)
            });
            let Some(duration_us) = duration_us else {
                return;
            };
            let times: Vec<u64> = (0..VIDEO_THUMBNAILS as u64)
                .map(|index| (2 * index + 1) * duration_us / (2 * VIDEO_THUMBNAILS as u64) / 1000)
                .collect();
            let cells = f32::from(u8::try_from(VIDEO_THUMBNAILS).unwrap_or(u8::MAX));
            let cell = DIALOG_WIDTH_PT / cells;
            let thumb_px = device_px([cell, crate::design::TIMELINE_HEIGHT_PT], scale);
            let landed = updates.clone();
            let _ = tokio::task::spawn_blocking(move || {
                engine.thumbnails(
                    bytes,
                    &times,
                    thumb_px,
                    &|index, frame| {
                        let surface = NativeSurface::new();
                        if surface.push_bytes(byte_frame(frame), 0).is_ok() {
                            landed
                                .send(move |shell| shell.video_thumbnail(opening, index, surface));
                        }
                    },
                    &stop_reading,
                )
            })
            .await;
        });
    }

    /// The video's facts landed: its choices, and the timeline on its frames.
    fn video_inspected(
        &mut self,
        opening: u64,
        inspection: Option<papo_sdk::ExportInspection>,
        room_bytes: u64,
    ) -> bool {
        let Some(open) = self.editor.as_mut().filter(|open| open.opening == opening) else {
            return false;
        };
        let Some(inspection) = inspection else {
            return false;
        };
        let edit = open.editor.saved().edit;
        let choices =
            VideoChoices::new(inspection.facts, inspection.capabilities, &edit, room_bytes);
        if let Some(grid) = choices.grid() {
            open.editor.set_trimming(grid);
        }
        open.editor.video = Some(choices);
        true
    }

    fn video_preview_opened(&mut self, opening: u64, surface: NativeSurface) -> bool {
        let Some(open) = self.editor.as_mut().filter(|open| open.opening == opening) else {
            return false;
        };
        open.media.preview = Some(surface);
        true
    }

    fn video_thumbnail(&mut self, opening: u64, index: usize, surface: NativeSurface) -> bool {
        let Some(open) = self.editor.as_mut().filter(|open| open.opening == opening) else {
            return false;
        };
        let thumbnails = &mut open.media.thumbnails;
        if thumbnails.len() < VIDEO_THUMBNAILS {
            thumbnails.resize(VIDEO_THUMBNAILS, None);
        }
        if let Some(slot) = thumbnails.get_mut(index) {
            *slot = Some(surface);
        }
        true
    }

    fn video_choices(&mut self) -> Option<&mut VideoChoices> {
        self.editor.as_mut()?.editor.video.as_mut()
    }

    /// "Cut exactly here".
    pub(crate) fn editor_toggle_exact_cut(&mut self) {
        if let Some(video) = self.video_choices() {
            video.cut = match video.cut {
                TrimCut::Exact => TrimCut::Lossless,
                _ => TrimCut::Exact,
            };
        }
    }

    /// Fit's "Lower the frame rate": at most 30 frames a second, or the source's again. A
    /// resolution agreed to was for the other rate: it is asked again.
    pub(crate) fn editor_toggle_frame_rate(&mut self) {
        if let Some(video) = self.video_choices() {
            video.frame_rate = match video.frame_rate {
                FrameRateChoice::AtMost30 => FrameRateChoice::Source,
                _ => FrameRateChoice::AtMost30,
            };
            video.allow_height = None;
        }
    }

    /// "Send at 720p": the lower resolution the size needs, agreed to (`on`) or taken back. The
    /// switch says which: a consent to another side, left from a shorter trim, is replaced.
    pub(crate) fn editor_set_lower(&mut self, short_side: u32, on: bool) {
        if let Some(video) = self.video_choices() {
            video.allow_height = on.then_some(short_side);
        }
    }

    /// Opens the Size dropdown below its button.
    pub(crate) fn editor_size_menu(&mut self) {
        let Some(video) = self
            .editor
            .as_ref()
            .and_then(|open| open.editor.video.as_ref())
        else {
            return;
        };
        let fit = matches!(video.size, SizeChoice::FitTo { .. });
        let automatic = matches!(video.size, SizeChoice::Automatic { .. });
        let smaller = matches!(video.size, SizeChoice::Smaller { .. });
        let items = vec![
            MenuItem::plain(
                "menu-size-original",
                strings::editor_size_original(),
                MenuAction::EditorSize(SizePick::Original),
                false,
            )
            .with_sub(Some(strings::editor_size_original_sub().to_owned()))
            .with_radio(!fit && !automatic && !smaller),
            MenuItem::plain(
                "menu-size-automatic",
                strings::editor_size_automatic(),
                MenuAction::EditorSize(SizePick::Automatic),
                false,
            )
            .with_sub(Some(strings::editor_size_automatic_sub().to_owned()))
            .with_radio(automatic),
            MenuItem::plain(
                "menu-size-smaller",
                strings::editor_size_smaller(),
                MenuAction::EditorSize(SizePick::Smaller),
                false,
            )
            .with_sub(Some(strings::editor_size_smaller_sub().to_owned()))
            .with_radio(smaller),
            MenuItem::plain(
                "menu-size-fit",
                strings::editor_size_fit(),
                MenuAction::EditorSize(SizePick::Fit),
                false,
            )
            .with_sub(Some(strings::editor_size_fit_sub().to_owned()))
            .with_radio(fit),
        ];
        // No room left in the message: nothing to make it fit in.
        let items = if video.offers_fit() {
            items
        } else {
            items.into_iter().take(1).collect()
        };
        self.nav.menu = Some(OpenMenu::new(
            Placement::Below(SIZE_KEY.to_owned()),
            SIZE_KEY.to_owned(),
            items,
        ));
    }

    /// Opens the Fit ceiling dropdown below its button.
    pub(crate) fn editor_fit_menu(&mut self) {
        let Some(video) = self
            .editor
            .as_ref()
            .and_then(|open| open.editor.video.as_ref())
        else {
            return;
        };
        let current = match video.size {
            SizeChoice::FitTo { max_bytes } => Some(max_bytes),
            _ => None,
        };
        let items = video
            .fit_choices()
            .into_iter()
            .map(|bytes| {
                MenuItem::plain(
                    &format!("menu-fit-{bytes}"),
                    strings::editor_fit_up_to(bytes),
                    MenuAction::EditorFitTo(bytes),
                    false,
                )
                .with_radio(current == Some(bytes))
            })
            .collect();
        self.nav.menu = Some(OpenMenu::new(
            Placement::Below(FIT_KEY.to_owned()),
            FIT_KEY.to_owned(),
            items,
        ));
    }

    /// A Size picked: Original, or Fit at the largest ceiling the message has room for.
    pub(crate) fn editor_size_picked(&mut self, pick: SizePick, tx: &mut Tx) {
        if let Some(video) = self.video_choices() {
            let size = match pick {
                SizePick::Original => SizeChoice::Original,
                // Picked by hand: tried whatever the video's bitrate.
                SizePick::Automatic => SizeChoice::Automatic {
                    only_if_large: false,
                    max_bytes: video.room_bytes,
                },
                SizePick::Smaller => SizeChoice::Smaller {
                    max_bytes: video.room_bytes,
                },
                SizePick::Fit => match video.size {
                    fit @ SizeChoice::FitTo { .. } => fit,
                    _ => SizeChoice::FitTo {
                        max_bytes: video.fit_choices().last().copied().unwrap_or(0),
                    },
                },
            };
            video.choose_size(size);
        }
        tx.focus(SIZE_KEY, true);
    }

    /// A Fit ceiling picked.
    pub(crate) fn editor_fit_picked(&mut self, max_bytes: u64, tx: &mut Tx) {
        if let Some(video) = self.video_choices() {
            video.choose_size(SizeChoice::FitTo { max_bytes });
        }
        tx.focus(FIT_KEY, true);
    }

    /// A tray tile's menu item (Edit, Remove, a failed tile's Try again or Use original), or the
    /// editor's Size and Fit choices.
    pub(crate) fn preparation_menu_picked(&mut self, action: &MenuAction, tx: &mut Tx) {
        match *action {
            MenuAction::RemoveTile(tile) => {
                self.remove_tile(tile, tx);
            }
            MenuAction::EditTile(tile) => self.edit_tile(tile),
            MenuAction::RetryTile(tile) => self.retry_tile(tile),
            MenuAction::UseOriginalTile(tile) => self.use_original_tile(tile, tx),
            MenuAction::EditorSize(pick) => self.editor_size_picked(pick, tx),
            MenuAction::EditorFitTo(bytes) => self.editor_fit_picked(bytes, tx),
            _ => {}
        }
    }

    /// Whether the open menu is the editor's own (its Size or Fit dropdown): it is drawn over
    /// the editor's dialog, and goes with it.
    pub(crate) fn editor_menu_open(&self) -> bool {
        self.editor.is_some()
            && self
                .nav
                .menu
                .as_ref()
                .is_some_and(|menu| menu.trigger == SIZE_KEY || menu.trigger == FIT_KEY)
    }

    /// Closes the editor, and its dropdown with it.
    pub(crate) fn close_editor(&mut self) {
        if self.editor_menu_open() {
            self.nav.menu = None;
        }
        self.editor = None;
    }

    /// What the message of the tile being opened has left for it, in bytes.
    pub(super) fn room_for(
        &self,
        key: crate::timeline::TimelineKey,
        id: crate::composer::tray::TileId,
    ) -> u64 {
        let (_, held_bytes) = self.composer.tray_load(key);
        // The tile's own bytes are what it is being edited into: count it as the tray does,
        // then give its share back.
        let own = self
            .composer
            .tile(key, id)
            .and_then(crate::composer::tray::Tile::counted_bytes)
            .unwrap_or(0);
        MAX_MESSAGE_ATTACHMENT_BYTES.saturating_sub(held_bytes.saturating_sub(own))
    }
}

/// `points` at `scale`, in device pixels, at least two each.
fn device_px(points: [f32; 2], scale: f32) -> [u32; 2] {
    points.map(|side| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a dialog's side in pixels, positive and small"
        )]
        let px = (side * scale).round().max(2.0) as u32;
        px
    })
}
