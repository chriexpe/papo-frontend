//! Server settings › Emoji's two controls (`docs/design.md` §8, Christian 2026-12-03): Add
//! emoji's form (the picture slot, the name field between colons, Add) and the grid of the
//! server's emoji, each tile with a × that shows on hover or focus and asks inside the tile.
//!
//! Owns their look; the draft is the panel's (`SettingsPanel::emoji_draft`), choosing, adding
//! and deleting are the shell's (`shell/server_settings_emoji.rs`).

use rune::{El, TextEdit, col, el, icon, row, text, text_input};

use super::RowId;
use super::chip::{Tone, chip, idle_chip};
use super::rows::{EmojiCell, EmojiForm, FormNote};
use super::scope::DraftPicture;
use crate::design::settings::{ROW_INSET_PT, ROW_PADDING};
use crate::design::{
    FOCUS_RING_PT, Look, PILL_OUTLINE_PT, RADIUS_CONTROL, SPACE_LG, SPACE_MD, SPACE_SM,
    TILE_REMOVE_ICON_PT, TILE_REMOVE_INSET_PT, TILE_REMOVE_PT, TYPE_BODY, TYPE_BODY_MEDIUM,
    TYPE_CAPTION,
};
use crate::icons::{PLUS, X};
use crate::image_editor::cut::cut_picture;
use crate::shell::Shell;
use crate::shell::call_keys::HearsCallKeys;
use crate::strings;

/// Add emoji's picture slot, in points.
const SLOT_PT: f32 = 64.0;
/// The slot's dashed outline: its width, then dash and gap.
const SLOT_DASH_PT: (f32, f32, f32) = (1.5, 5.0, 4.0);
/// The name field's outline.
const FIELD_OUTLINE_PT: f32 = 1.0;
/// A tile of the grid (tall enough for its question and two buttons), and the emoji's image
/// in it, in points.
const CELL_PT: (f32, f32) = (104.0, 120.0);
const CELL_IMAGE_PT: f32 = 48.0;

/// Add emoji's form: the slot (its picture once chosen), the field with its line, and Add.
pub(super) fn form(
    id: RowId,
    title: &str,
    form: &EmojiForm,
    name: &TextEdit,
    picture: Option<&DraftPicture>,
    look: &Look,
) -> El {
    let field = row()
        .w_full()
        .min_w(0.0)
        .gap(look.space(SPACE_SM))
        .center_y()
        .px(look.space(SPACE_MD))
        .py(look.space(SPACE_SM))
        .radius(look.radius(RADIUS_CONTROL))
        .border(FIELD_OUTLINE_PT, look.palette.line_strong)
        .child(colon(look))
        .child(
            text_input(name, look.font(TYPE_BODY))
                .hearing_call_physical_releases()
                .key(format!("{}-field", id.key()))
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(look.palette.text_primary)
                .placeholder(
                    strings::server_emoji_name_placeholder().to_owned(),
                    look.palette.text_muted,
                )
                .caret(look.palette.accent, look.palette.text_selection)
                .label(strings::server_emoji_name().to_owned())
                .on_edit(Shell::server_emoji_name_mut)
                .on_submit(Shell::add_emoji),
        );
    let (line, line_ink) = match &form.note {
        FormNote::Count(count) => (count.clone(), look.palette.text_muted),
        FormNote::Refused(why) => ((*why).to_owned(), look.palette.danger),
    };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(look.space(SPACE_SM))
        .child(
            text(title.to_owned())
                .font(look.font(TYPE_BODY_MEDIUM))
                .color(look.palette.text_primary)
                .wrap_anywhere(),
        )
        .child(field)
        .child(
            text(line)
                .font(look.font(TYPE_CAPTION))
                .color(line_ink)
                .wrap_anywhere(),
        );
    let add_key = format!("{}-add", id.key());
    let add = if form.can_add {
        chip(
            add_key,
            strings::server_add(),
            strings::server_add_emoji(),
            Tone::Accent,
            |shell: &mut Shell, tx| shell.add_emoji(tx),
            look,
        )
    } else {
        idle_chip(
            add_key,
            strings::server_add(),
            strings::server_add_emoji(),
            Tone::Accent,
            look,
        )
    };
    row()
        .key(id.key())
        .w_full()
        .py(look.space(ROW_PADDING))
        .px(ROW_INSET_PT)
        .gap(look.space(SPACE_LG))
        .center_y()
        .role("group")
        .label(title.to_owned())
        .busy(form.busy)
        .child(slot(id, picture, form.full, look))
        .child(words)
        .child(add)
}

/// The colon an emoji's name is written after, at the field's start.
fn colon(look: &Look) -> El {
    text(":".to_owned())
        .font(look.font(TYPE_BODY))
        .color(look.palette.text_muted)
        .a11y_hidden()
}

/// The picture slot: dashed with a + until a picture is chosen, then the picture as it will be
/// cut. Pressing it opens the file chooser (again).
fn slot(id: RowId, picture: Option<&DraftPicture>, full: bool, look: &Look) -> El {
    let spoken = if picture.is_some() {
        strings::server_emoji_change_picture()
    } else {
        strings::server_emoji_choose_picture()
    };
    let mut slot = el()
        .key(format!("{}-picture", id.key()))
        .size(SLOT_PT, SLOT_PT)
        .center()
        .radius(look.radius(RADIUS_CONTROL))
        .clip_rounded(look.radius(RADIUS_CONTROL))
        .role("button")
        .label(spoken.to_owned());
    slot = match picture {
        Some(DraftPicture {
            picture,
            preview: Some(preview),
            size_px,
        }) => slot.child(cut_picture(preview, *size_px, &picture.edit, SLOT_PT)),
        // Chosen but not drawable: the slot still says a picture is there.
        Some(_) => slot.fill(look.palette.surface_hover),
        None => slot
            .border(SLOT_DASH_PT.0, look.palette.line_strong)
            .border_dash(SLOT_DASH_PT.1, SLOT_DASH_PT.2)
            .child(icon(&PLUS, TILE_REMOVE_PT).color(look.palette.text_muted)),
    };
    if full {
        return slot.disabled(true);
    }
    slot.hover(look.palette.surface_hover)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(|shell: &mut Shell, tx| shell.pick_emoji_picture(tx))
}

/// The server's emoji as tiles that wrap at the row's width.
pub(super) fn grid(id: RowId, title: &str, cells: Vec<EmojiCell>, look: &Look) -> El {
    row()
        .key(id.key())
        .w_full()
        .flex_wrap()
        .gap(look.space(SPACE_MD))
        .py(look.space(ROW_PADDING))
        .px(ROW_INSET_PT)
        .role("list")
        .label(title.to_owned())
        .children(cells.into_iter().map(|emoji| cell(emoji, look)))
}

/// One emoji's tile: its image and name, and the × in its corner; asking, the question and
/// its two buttons instead.
fn cell(emoji: EmojiCell, look: &Look) -> El {
    let row_id = RowId::ServerEmojiItem(emoji.id);
    let key = row_id.key();
    let written = format!(":{}:", emoji.name);
    let tile = col()
        .key(key.clone())
        .size(CELL_PT.0, CELL_PT.1)
        .center()
        .gap(look.space(SPACE_SM))
        .px(look.space(SPACE_SM))
        .py(look.space(SPACE_SM))
        .radius(look.radius(RADIUS_CONTROL))
        .fill(look.palette.surface_hover)
        .role("listitem")
        .label(written.clone());
    if emoji.asking || emoji.busy {
        return tile
            .busy(emoji.busy)
            .child(
                text(strings::server_emoji_delete_short().to_owned())
                    .font(look.font(TYPE_CAPTION))
                    .color(look.palette.text_primary),
            )
            .child(chip(
                format!("{key}-confirm"),
                strings::server_delete(),
                &strings::server_delete_emoji_spoken(&written),
                Tone::Danger,
                move |shell: &mut Shell, tx| shell.settings_action(row_id, tx),
                look,
            ))
            .child(chip(
                format!("{key}-cancel"),
                strings::button_cancel(),
                strings::button_cancel(),
                Tone::Plain,
                |shell: &mut Shell, _tx| shell.settings_cancel_ask(),
                look,
            ));
    }
    tile.hover_group()
        .child(crate::emoji_images::emoji_square(
            &emoji.look,
            CELL_IMAGE_PT,
            &written,
            CELL_IMAGE_PT,
            look,
        ))
        .child(
            text(emoji.name)
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_secondary)
                .max_lines(1)
                .truncate(),
        )
        .child(remove(row_id, &written, emoji.usable, &key, look))
}

/// A tile's ×: in its top right corner, shown while the tile is hovered or the × has focus.
fn remove(row_id: RowId, written: &str, usable: bool, tile_key: &str, look: &Look) -> El {
    let button = row()
        .key(format!("{tile_key}-remove"))
        .pin(
            None,
            Some(TILE_REMOVE_INSET_PT),
            Some(TILE_REMOVE_INSET_PT),
            None,
        )
        .size(TILE_REMOVE_PT, TILE_REMOVE_PT)
        .center()
        .radius(TILE_REMOVE_PT / 2.0)
        .fill(look.palette.surface_pill)
        .border(PILL_OUTLINE_PT, look.palette.line_pill)
        .role("button")
        .label(strings::server_delete_emoji_spoken(written))
        .group_opacity(0.0, 1.0)
        .group_focus_within(tile_key.to_owned())
        .child(icon(&X, TILE_REMOVE_ICON_PT).color(look.palette.text_secondary));
    if !usable {
        return button.disabled(true);
    }
    button
        .hover(look.palette.surface_pill_hover)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(move |shell: &mut Shell, tx| shell.settings_ask(row_id, tx))
}
