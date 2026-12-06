//! The video editor's dropdowns (`docs/design.md` §14.10): Size (Original, the two Compact
//! choices, Fit to size) and Fit's ceilings, and what picking one does; also a tray tile's
//! menu items for its preparation. The choices' rules are `image_editor::video`'s; the editor's
//! other glue `video_editing`'s.

use papo_sdk::SizeChoice;
use rune::Tx;

use super::Shell;
use super::video_editing::{FIT_KEY, SIZE_KEY, SizePick};
use crate::menu::{MenuAction, MenuItem, OpenMenu, Placement};
use crate::strings;

impl Shell {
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
}
