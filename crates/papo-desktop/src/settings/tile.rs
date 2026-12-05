//! A settings page's tiles (`docs/design.md` §8, Rows): a group's rows as one block, each row
//! on its tile with the tile's corners, and the row's line under it (a failed save, a refused
//! domain, Start at login's note). Which control a row draws is chosen here.
//!
//! Owns the tiles; the controls are `controls`' and the special rows' own modules'.

use rune::{El, col, el, text};

use super::controls::{Ctx, directions, plain_row};
use super::rows::{Group, Kind, Row};
use super::{RowId, colour_field};
use crate::design::settings::{GROUP_TITLE_GAP, TILE_INNER_RADIUS, TILE_OUTER_RADIUS};
use crate::design::{SPACE_SM, SPACE_XS, TYPE_SMALL_MEDIUM};
use crate::strings;

/// A group: its optional title, then its rows as one block of tiles.
pub(super) fn group(group: Group, cx: &Ctx<'_>) -> El {
    let look = cx.look;
    let count = group.rows.len();
    let tiles = col().w_full().gap(look.space(SPACE_XS)).children(
        group
            .rows
            .into_iter()
            .enumerate()
            .map(|(index, row)| tile(row, index == 0, index + 1 == count, cx)),
    );
    let mut block = col().w_full().gap(look.space(GROUP_TITLE_GAP));
    if let Some(title) = group.title {
        block = block.child(
            el().px(look.space(SPACE_SM)).child(
                text(title)
                    .font(look.font(TYPE_SMALL_MEDIUM))
                    .color(look.palette.text_secondary)
                    .role("heading")
                    .level(3),
            ),
        );
    }
    block.child(tiles)
}

/// One row on its tile, and its danger line when its save failed.
pub(super) fn tile(setting: Row, first: bool, last: bool, cx: &Ctx<'_>) -> El {
    let look = cx.look;
    let (outer, inner) = (
        look.radius(TILE_OUTER_RADIUS),
        look.radius(TILE_INNER_RADIUS),
    );
    let top = if first { outer } else { inner };
    let bottom = if last { outer } else { inner };
    let setting_id = setting.id;
    let failed = cx.failed == Some(setting.id);
    let refused = matches!(setting.kind, Kind::DomainField) && cx.domain_refused;
    let body = match setting.kind {
        Kind::Slider(slider) => super::slider::view(&setting, slider, cx),
        Kind::Meter(meter, mark) => super::meter::view(&setting, meter, mark, look),
        Kind::CameraPreview(ref preview) => super::camera_preview::view(&setting, preview, look),
        Kind::ColourField => colour_field::view(cx.appearance, cx.colour, look),
        Kind::Directions(current) => directions(&setting, current, look),
        Kind::DomainField => super::domain_field::view(cx.domain, look),
        Kind::Destructive { .. } => super::actions::destructive(setting, look),
        Kind::Person(_) => super::actions::person(setting, look),
        Kind::EmojiForm(_)
        | Kind::EmojiGrid(_)
        | Kind::Copyable(_)
        | Kind::AuditChips(_)
        | Kind::AuditLine(_) => server_control(setting, cx),
        Kind::RoleColour {
            role,
            ref colour,
            usable,
        } => super::role_colour::swatches(role, colour.as_deref(), usable, look),
        Kind::RoleColourDisc { role, colour } => colour_field::role_disc(role, colour, look),
        Kind::Search(ref placeholder) => {
            super::list_search::view(setting.id, cx.list_search, placeholder, look)
        }
        Kind::Picture(use_) => {
            super::picture_row::view(&setting, use_, cx.pictures, cx.waiting, look)
        }
        Kind::PasswordForm => super::password_form::view(
            cx.password,
            setting.sub.clone(),
            cx.waiting == Some(setting.id),
            !cx.server,
            look,
        ),
        Kind::Text {
            value,
            placeholder,
            most,
            editable,
        } => super::text_row::view(
            super::text_row::TextRow {
                id: setting.id,
                editing: cx
                    .editing
                    .filter(|(row, _)| *row == setting.id)
                    .map(|(_, edit)| edit),
                waiting: cx.waiting == Some(setting.id),
                title: setting.title,
                sub: setting.sub,
                value,
                placeholder,
                most,
                // One account call at a time: no row edits while one waits.
                editable: editable && cx.waiting.is_none(),
                refused: cx
                    .editing
                    .filter(|(row, _)| *row == setting.id)
                    .and_then(|(_, edit)| field_refusal(setting.id, &edit.text)),
            },
            look,
        ),
        _ => plain_row(setting, look),
    };
    let corners = [top, top, bottom, bottom];
    // The row takes its tile's corners too, so its focus highlight and
    // ring follow them rather than squaring them off.
    // Keyed by its row, so a row that changes place (a channel moved) slides there with its
    // tile instead of the tiles staying put while their contents swap.
    let tile = el()
        .key(format!("{}-tile", setting_id.key()))
        .w_full()
        .corners(corners)
        .fill(look.palette.surface_tile)
        .child(body.corners(corners));
    let line = if refused {
        Some(super::lines::refused_line(look))
    } else if failed {
        Some(super::lines::failed_line(setting_id, look))
    } else {
        cx.at_login_note
            .filter(|_| setting_id == RowId::StartAtLogin)
            .map(|note| super::lines::at_login_line(note, look))
    };
    match line {
        Some(line) => col()
            .w_full()
            .gap(look.space(SPACE_XS))
            .child(tile)
            .child(line),
        None => tile,
    }
}

/// Why server settings field `id` can't save `text`: a colour code that isn't one.
fn field_refusal(id: RowId, text: &str) -> Option<&'static str> {
    let text = text.trim();
    match id {
        RowId::RoleColourHex(_) if !super::role_colour::accepts_typed(text) => {
            Some(strings::server_colour_refused())
        }
        _ => None,
    }
}

/// A server settings row that is its own control: Add emoji's form, the emoji grid, a value to
/// copy, the Audit log's chips and its entries.
fn server_control(setting: Row, cx: &Ctx<'_>) -> El {
    let look = cx.look;
    match setting.kind {
        Kind::EmojiForm(ref form) => super::emoji_form::form(
            setting.id,
            &setting.title,
            form,
            &cx.emoji_draft.name,
            cx.emoji_draft.picture.as_ref(),
            look,
        ),
        Kind::EmojiGrid(cells) => super::emoji_form::grid(setting.id, &setting.title, cells, look),
        Kind::Copyable(_) => super::actions::copyable(setting, look),
        Kind::AuditChips(ref chips) => super::audit_view::chips(setting.id, chips, look),
        Kind::AuditLine(ref line) => super::audit_view::line(setting.id, line, look),
        _ => el(),
    }
}
