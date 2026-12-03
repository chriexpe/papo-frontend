//! Server settings › Audit log's two controls (`docs/design.md` §8): the row of filter chips
//! (each highlighted when it isn't at its default; Type, Channel, Date and Order open a menu
//! below themselves; Clear filters at the end while anything is set) and an entry's line (its
//! family's icon in a circle, red with a bin for what removes something, the sentence with
//! people in bold and channels in the link colour, each pressable to filter by it, and the
//! time).
//!
//! Owns their look; the filters and the menus are the shell's
//! (`shell/server_settings_audit.rs`).

use rune::{El, Link, LinkPaint, Span, el, icon, rich, row, text};

use super::RowId;
use super::audit_filter::{AuditChip, AuditFilter, AuditPeriod, family_name, period_name};
use super::audit_words::Piece;
use super::rows::server_audit::{AuditChips, AuditLine};
use crate::design::settings::{CHIP_HEIGHT, ROW_INSET_PT, ROW_PADDING, TILE_OUTER_RADIUS};
use crate::design::{
    FOCUS_RING_PT, LINK_UNDERLINE_ALPHA, Look, ROW_ICON_PT, SPACE_LG, SPACE_MD, SPACE_SM,
    TYPE_BODY, TYPE_CAPTION, TYPE_SMALL_MEDIUM, WEIGHT_SEMIBOLD,
};
use crate::icons::{CHAT, CHEVRON_DOWN, GEAR, HASH, MEMBERS, TRASH, USER};
use crate::shell::Shell;
use crate::strings;
use papo_sdk_ui::AuditFamily;

/// An entry's icon circle, in points.
const ENTRY_ICON_PT: f32 = 32.0;
/// How strongly an entry's circle tints its icon colour.
const ICON_TINT_ALPHA: f32 = 0.14;

/// The chips under the person search.
pub(super) fn chips(id: RowId, chips: &AuditChips, look: &Look) -> El {
    let filter = chips.filter;
    let mut line = row()
        .key(id.key())
        .w_full()
        .flex_wrap()
        .gap(look.space(SPACE_SM))
        .py(look.space(ROW_PADDING))
        .px(ROW_INSET_PT)
        .role("toolbar")
        .label(strings::server_audit().to_owned());
    for chip in [
        AuditChip::Deleted,
        AuditChip::Type,
        AuditChip::Channel,
        AuditChip::Date,
        AuditChip::Order,
    ] {
        line = line.child(filter_chip(
            chip,
            &label(chip, chips),
            filter.set(chip),
            look,
        ));
    }
    if filter.any() || chips.person {
        line = line.child(filter_chip(
            AuditChip::Clear,
            strings::server_audit_clear(),
            false,
            look,
        ));
    }
    line
}

/// What chip `chip` says: its name at its default, else what it is set to.
fn label(chip: AuditChip, chips: &AuditChips) -> String {
    let filter: AuditFilter = chips.filter;
    let named = match chip {
        AuditChip::Deleted => strings::server_audit_chip_deleted(),
        AuditChip::Type => filter
            .family
            .map_or(strings::server_audit_chip_type(), family_name),
        AuditChip::Channel => {
            return chips
                .channel
                .clone()
                .unwrap_or_else(|| strings::server_audit_chip_channel().to_owned());
        }
        AuditChip::Date => match filter.period {
            AuditPeriod::Any => strings::server_audit_chip_date(),
            period => period_name(period),
        },
        AuditChip::Order if filter.oldest_first => strings::server_audit_order_oldest(),
        AuditChip::Order => strings::server_audit_chip_order(),
        AuditChip::Clear => strings::server_audit_clear(),
    };
    named.to_owned()
}

/// One chip: the accent's soft fill while set; a menu chip ends in ⌄.
fn filter_chip(chip: AuditChip, word: &str, set: bool, look: &Look) -> El {
    let (fill, ink) = if set {
        (look.palette.accent_soft, look.palette.text_primary)
    } else {
        (look.palette.surface_hover, look.palette.text_secondary)
    };
    let menu = matches!(
        chip,
        AuditChip::Type | AuditChip::Channel | AuditChip::Date | AuditChip::Order
    );
    let row_id = RowId::AuditChip(chip);
    let mut face = row()
        .key(row_id.key())
        .h(look.space(CHIP_HEIGHT))
        .px(look.space(SPACE_MD))
        .gap(look.space(SPACE_SM))
        .center_y()
        .radius(Look::nested_radius(
            look.radius(TILE_OUTER_RADIUS),
            look.space(SPACE_MD),
        ))
        .fill(fill)
        .hover(look.palette.surface_pill_hover)
        .role(if chip == AuditChip::Deleted {
            "switch"
        } else {
            "button"
        })
        .label(word.to_owned())
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .child(
            text(word.to_owned())
                .font(look.font(TYPE_SMALL_MEDIUM))
                .color(ink),
        );
    if chip == AuditChip::Deleted {
        face = face.checked(set);
    }
    if menu {
        face = face.child(icon(&CHEVRON_DOWN, ROW_ICON_PT * 0.75).color(ink));
    }
    let drawn = look.theme();
    face.on_press_tx(move |shell: &mut Shell, tx| match chip {
        AuditChip::Deleted => shell.audit_toggle_deleted(),
        AuditChip::Clear => shell.audit_clear(),
        _ => shell.settings_choice(row_id, drawn, tx),
    })
}

/// An entry: its icon, its sentence, its time.
pub(super) fn line(id: RowId, entry: &AuditLine, look: &Look) -> El {
    let (shape, ink) = if entry.removes {
        (&TRASH, look.palette.danger)
    } else {
        (family_icon(entry.family), look.palette.text_secondary)
    };
    let badge = el()
        .size(ENTRY_ICON_PT, ENTRY_ICON_PT)
        .center()
        .radius(ENTRY_ICON_PT / 2.0)
        .fill(ink.alpha(ICON_TINT_ALPHA))
        .a11y_hidden()
        .child(icon(shape, ROW_ICON_PT).color(ink));
    row()
        .key(id.key())
        .w_full()
        .py(look.space(ROW_PADDING))
        .px(ROW_INSET_PT)
        .gap(look.space(SPACE_LG))
        .center_y()
        .role("listitem")
        .child(badge)
        .child(sentence(&entry.pieces, look).grow(1.0).min_w(0.0))
        .child(
            text(entry.time.clone())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_muted),
        )
}

/// A family's icon.
fn family_icon(family: Option<AuditFamily>) -> &'static rune::Icon {
    match family {
        Some(AuditFamily::Messages) => &CHAT,
        Some(AuditFamily::Channels) => &HASH,
        Some(AuditFamily::Roles) => &MEMBERS,
        Some(AuditFamily::Members) => &USER,
        Some(AuditFamily::Server) | None => &GEAR,
    }
}

/// The sentence as one wrapping text: people and names in bold, channels in the link colour,
/// people and known channels pressable.
fn sentence(pieces: &[Piece], look: &Look) -> El {
    let mut whole = String::new();
    let mut spans = Vec::new();
    let mut links = Vec::new();
    for piece in pieces {
        let start = whole.len();
        match piece {
            Piece::Text(words) => whole.push_str(words),
            Piece::Name(name) => {
                whole.push_str(name);
                spans.push(Span::new(start, whole.len()).weight(WEIGHT_SEMIBOLD));
            }
            Piece::Person { name, filter } => {
                whole.push_str(name);
                spans.push(
                    Span::new(start, whole.len())
                        .weight(WEIGHT_SEMIBOLD)
                        .color(look.palette.text_primary),
                );
                links.push((start..whole.len(), format!("person:{filter}")));
            }
            Piece::Channel { name, id } => {
                whole.push_str(name);
                spans.push(Span::new(start, whole.len()).color(look.palette.link));
                if let Some(id) = id {
                    links.push((start..whole.len(), format!("channel:{id}")));
                }
            }
        }
    }
    let underline = LinkPaint::new().underline(look.palette.link.alpha(LINK_UNDERLINE_ALPHA));
    let mut text = rich(whole, spans)
        .font(look.font(TYPE_BODY))
        .color(look.palette.text_secondary)
        .wrap_anywhere();
    for (range, id) in links {
        text = text.link(Link::new(range, id).hover(underline).focused(underline));
    }
    text.on_link(|shell: &mut Shell, id: &str, _tx| shell.audit_link(id))
}
