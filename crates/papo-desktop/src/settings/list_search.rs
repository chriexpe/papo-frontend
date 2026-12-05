//! Server settings' people search (`docs/design.md` §8, People and moderation: "Search
//! people"): a field on its tile that narrows the lists under it as it is typed, by name,
//! @username or the start of an id.
//!
//! Owns the field's look; the text is the panel's (`SettingsPanel::list_search`).

use rune::{El, TextEdit, icon, row, text_input};

use super::RowId;
use crate::design::settings::{ROW_INSET_PT, ROW_MIN_HEIGHT, ROW_PADDING};
use crate::design::{Look, ROW_ICON_PT, SPACE_MD, TYPE_BODY};
use crate::icons::SEARCH;
use crate::shell::Shell;
use crate::shell::call_keys::HearsCallKeys;

pub(super) fn view(id: RowId, edit: &TextEdit, placeholder: &str, look: &Look) -> El {
    row()
        .key(id.key())
        .w_full()
        .min_h(look.space(ROW_MIN_HEIGHT))
        .py(look.space(ROW_PADDING))
        .px(ROW_INSET_PT)
        .gap(look.space(SPACE_MD))
        .center_y()
        .role("search")
        .child(icon(&SEARCH, ROW_ICON_PT).color(look.palette.text_muted))
        .child(
            text_input(edit, look.font(TYPE_BODY))
                .hearing_call_physical_releases()
                .key(format!("{}-field", id.key()))
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(look.palette.text_primary)
                .placeholder(placeholder.to_owned(), look.palette.text_muted)
                .caret(look.palette.accent, look.palette.text_selection)
                .label(placeholder.to_owned())
                .on_edit(Shell::server_list_search_mut),
        )
}
