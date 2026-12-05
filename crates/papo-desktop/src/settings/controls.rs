//! A group of rows and each row's control (`docs/design.md` §8, Rows): the
//! tile (rows in a group are one block, 2 pt apart, outer corners 16 and
//! inner 4), a switch, a choice with its menu, a sub-page's ›, the accent
//! swatches and the starting-point chips; sliders are `slider`'s. Every control is
//! reached by the keyboard and named for assistive technology; a row whose
//! save failed shows one `danger` line under it with Try again.
//!
//! Owns how a row looks and what its input asks for (a `Change`, a page, a
//! menu); the shell carries them out.

use rune::{El, col, el, icon, row, text};

use super::rows::{AtLoginNote, Kind, Row, direction_name};
use super::{Change, RowId};
use crate::appearance::Appearance;
use crate::appearance::presets::Direction;
use crate::design::settings::{
    CHIP_HEIGHT, KNOB, ROW_INSET_PT, ROW_MIN_HEIGHT, ROW_PADDING, SWITCH_KNOB_PT, SWITCH_PT,
    TILE_OUTER_RADIUS,
};
use crate::design::{
    FIELD_OUTLINE_PT, FOCUS_RING_PT, Look, ROW_ICON_PT, SPACE_LG, SPACE_MD, SPACE_SM, TYPE_BODY,
    TYPE_BODY_MEDIUM, TYPE_CAPTION, TYPE_SMALL_MEDIUM,
};
use crate::icons::{CHEVRON_DOWN, CHEVRON_RIGHT};
use crate::shell::Shell;
use crate::strings;

/// What a group needs besides its rows.
pub(super) struct Ctx<'a> {
    pub(super) look: &'a Look,
    /// The settings drawn (a drag's draft while one runs).
    pub(super) appearance: &'a Appearance,
    pub(super) failed: Option<RowId>,
    pub(super) colour: super::ColourState,
    /// The grain's tile for this theme, for Grain's slider.
    pub(super) grain: Option<&'a rune::Pixels>,
    /// Trusted domains' field, and whether what it held was refused.
    pub(super) domain: &'a rune::TextEdit,
    pub(super) domain_refused: bool,
    /// The text row being edited, and its field.
    pub(super) editing: Option<(RowId, &'a rune::TextEdit)>,
    /// The row whose account call is in flight.
    pub(super) waiting: Option<RowId>,
    pub(super) password: &'a super::PasswordForm,
    /// The panel's account's own photo and banner, once fetched.
    pub(super) pictures: Option<&'a crate::shell::Pictures>,
    /// Start at login's muted line, while it has one.
    pub(super) at_login_note: Option<AtLoginNote>,
    /// The panel shows server settings.
    pub(super) server: bool,
    /// Server settings' list search (people, emoji).
    pub(super) list_search: &'a rune::TextEdit,
    /// Add emoji's form: its name and picture.
    pub(super) emoji_draft: &'a super::scope::EmojiDraft,
}

/// A row's title, and its line under it when it has one.
fn row_words(title: &str, sub: Option<&str>, look: &Look) -> El {
    // Titles and summaries wrap at the row's width, never past its tile.
    let words = col().grow(1.0).min_w(0.0).child(
        text(title.to_owned())
            .font(look.font(TYPE_BODY_MEDIUM))
            .color(look.palette.text_primary)
            .wrap_anywhere(),
    );
    match sub {
        Some(sub) => words.child(
            text(sub.to_owned())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_muted)
                .wrap_anywhere(),
        ),
        None => words,
    }
}

/// A row of title, summary and its control at the end: a switch, a
/// choice, a sub-page or the accent swatches.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per row kind; the full list keeps a new kind from drawing nothing"
)]
pub(super) fn plain_row(setting: Row, look: &Look) -> El {
    let Row {
        id,
        title,
        sub,
        kind,
    } = setting;
    let words = row_words(&title, sub.as_deref(), look);
    let line = row()
        .key(id.key())
        .w_full()
        .min_h(look.space(ROW_MIN_HEIGHT))
        .py(look.space(ROW_PADDING))
        .px(ROW_INSET_PT)
        .gap(look.space(SPACE_LG))
        .center_y()
        .child(words);
    let opens = matches!(kind, Kind::Opens);
    let spoken = match &sub {
        Some(sub) => format!("{title}, {sub}"),
        None => title.clone(),
    };
    match kind {
        Kind::Switch(on) => pressable(line, look)
            .role("switch")
            .checked(on)
            .label(spoken)
            .on_press_tx(move |shell: &mut Shell, tx| {
                shell.settings_change(Change::Switch(id, !on), tx);
            })
            .child(switch(on, look)),
        Kind::Choice(value) => pressable(line, look)
            .role("button")
            .label(format!("{spoken}, {value}"))
            .on_press_tx({
                let drawn = look.theme();
                move |shell: &mut Shell, tx| shell.settings_choice(id, drawn, tx)
            })
            .child(value_text(&value, look))
            .child(icon(&CHEVRON_DOWN, ROW_ICON_PT).color(look.palette.text_muted)),
        Kind::SubPage(page, value) => sub_page(line, &spoken, page, &value, look),
        Kind::Accents(current) => line
            .label(spoken)
            .child(super::swatches::accents(current, look)),
        Kind::Hues(current) => line
            .label(spoken.clone())
            .child(super::swatches::hues(id, &spoken, current, look)),
        Kind::Remove(host) => line
            .label(spoken)
            .child(super::actions::remove_button(id, &host, look)),
        Kind::Site(site) => line
            .label(spoken)
            .child(super::actions::site_buttons(id, site, look)),
        Kind::Unblock(name) => match id {
            RowId::BlockedPerson(user) => line
                .label(spoken)
                .child(super::actions::unblock_button(id, user, &name, look)),
            _ => line,
        },
        Kind::Note | Kind::Info => line.role("status").label(spoken),
        Kind::Value(value) => line
            .label(format!("{spoken}, {value}"))
            .child(value_text(&value, look)),
        Kind::Ordered {
            page,
            value,
            up,
            down,
        } => super::ordered_row::view(line, id, &title, &spoken, (page, &value), [up, down], look),
        Kind::RoleItem {
            page,
            colour,
            count,
        } => super::role_colour::role_item(line, &spoken, page, (colour.as_deref(), &count), look),
        Kind::Action | Kind::Opens => pressable(line, look)
            .role("button")
            .label(spoken)
            .on_press_tx(move |shell: &mut Shell, tx| shell.settings_action(id, tx))
            .children(
                opens.then(|| icon(&CHEVRON_RIGHT, ROW_ICON_PT).color(look.palette.text_muted)),
            ),
        Kind::Folder => folder(line, &spoken, id, look),
        Kind::Key { value, listening } => key_row(id, line, &spoken, &value, listening, look),
        // A row that is its own control: the tile draws it (`tile.rs`).
        Kind::Slider(_)
        | Kind::Meter(..)
        | Kind::CameraPreview(_)
        | Kind::ColourField
        | Kind::Directions(_)
        | Kind::DomainField
        | Kind::Destructive { .. }
        | Kind::PasswordForm
        | Kind::Picture(_)
        | Kind::Text { .. }
        | Kind::RoleColour { .. }
        | Kind::RoleColourDisc { .. }
        | Kind::Person(_)
        | Kind::EmojiForm(_)
        | Kind::EmojiGrid(_)
        | Kind::Copyable(_)
        | Kind::AuditChips(_)
        | Kind::AuditLine(_)
        | Kind::Search(_) => line,
    }
}

/// A key row (Push to talk key, a shortcut anywhere): the key (or what to do), with ›; while it
/// listens, its prompt in the link colour. A press listens for a key, or opens the desktop's
/// own dialog.
fn key_row(id: RowId, line: El, spoken: &str, value: &str, listening: bool, look: &Look) -> El {
    let shown = if listening {
        text(value.to_owned())
            .font(look.font(TYPE_BODY_MEDIUM))
            .color(look.palette.link)
            .max_lines(1)
    } else {
        value_text(value, look)
    };
    pressable(line, look)
        .role("button")
        .label(format!("{spoken}, {value}"))
        .on_press_tx(move |shell: &mut Shell, _tx| shell.settings_key_row_pressed(id))
        .child(shown)
        .child(icon(&CHEVRON_RIGHT, ROW_ICON_PT).color(look.palette.text_muted))
}

/// A row that is one control: it takes the keyboard and the pointer, and
/// lights under them.
pub(super) fn pressable(line: El, look: &Look) -> El {
    line.focusable(true)
        .focus_highlight(look.palette.surface_hover)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
}

/// A row that opens `page`, its current `value` before ›.
fn sub_page(line: El, spoken: &str, page: super::PageId, value: &str, look: &Look) -> El {
    pressable(line, look)
        .role("link")
        .label(format!("{spoken}, {value}"))
        .on_press_tx(move |shell: &mut Shell, tx| shell.settings_page(page, tx))
        .child(value_text(value, look))
        .child(icon(&CHEVRON_RIGHT, ROW_ICON_PT).color(look.palette.text_muted))
}

/// A folder row: Change opens the system's folder chooser.
fn folder(line: El, spoken: &str, id: RowId, look: &Look) -> El {
    pressable(line, look)
        .role("button")
        .label(format!("{spoken}, {}", strings::settings_change()))
        .on_press_tx(move |shell: &mut Shell, tx| shell.settings_action(id, tx))
        .child(
            text(strings::settings_change())
                .font(look.font(TYPE_BODY_MEDIUM))
                .color(look.palette.link),
        )
}

/// A choice's or sub-page's current value, before its chevron.
/// One line, shortened before it could push the row's title out (a long category name).
pub(super) fn value_text(value: &str, look: &Look) -> El {
    text(value.to_owned())
        .font(look.font(TYPE_BODY))
        .color(look.palette.text_secondary)
        .max_lines(1)
        .shrink()
        .min_w(0.0)
}

/// A switch: the accent when on, a strong line when off, the knob at its
/// end.
pub(crate) fn switch(on: bool, look: &Look) -> El {
    let (width, height) = SWITCH_PT;
    let inset = (height - SWITCH_KNOB_PT) / 2.0;
    let track = if on {
        look.palette.accent
    } else {
        look.palette.line_strong
    };
    el().size(width, height)
        .radius(height / 2.0)
        .fill(track)
        .a11y_hidden()
        .child(
            el().absolute(
                if on {
                    width - inset - SWITCH_KNOB_PT
                } else {
                    inset
                },
                inset,
            )
            .size(SWITCH_KNOB_PT, SWITCH_KNOB_PT)
            .radius(SWITCH_KNOB_PT / 2.0)
            .fill(KNOB),
        )
}

/// Shape and type's starting points as three chips, the one the values
/// match pressed.
pub(super) fn directions(setting: &Row, current: Option<Direction>, look: &Look) -> El {
    el().w_full().padding(look.space(SPACE_MD)).child(
        row()
            .key(setting.id.key())
            .w_full()
            .gap(look.space(SPACE_SM))
            .role("radiogroup")
            .label(setting.title.clone())
            .focus_group()
            .children(Direction::ALL.into_iter().map(|direction| {
                let chosen = current == Some(direction);
                let (fill, ink) = if chosen {
                    (look.palette.accent_soft, look.palette.link)
                } else {
                    (look.palette.surface_tile, look.palette.text_secondary)
                };
                el().key(format!("settings-direction-{direction:?}"))
                    .grow(1.0)
                    .h(look.space(CHIP_HEIGHT))
                    .center()
                    // Concentric with the tile, alone in its group so
                    // round at every corner, one `space.md` out.
                    .radius(Look::nested_radius(
                        look.radius(TILE_OUTER_RADIUS),
                        look.space(SPACE_MD),
                    ))
                    .fill(fill)
                    .border(FIELD_OUTLINE_PT, look.palette.line_subtle)
                    .role("radio")
                    .checked(chosen)
                    .label(direction_name(direction))
                    .focusable(true)
                    .focus_selected(chosen)
                    .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
                    .on_press_tx(move |shell: &mut Shell, tx| {
                        shell.settings_change(Change::Direction(direction), tx);
                    })
                    .child(
                        text(direction_name(direction))
                            .font(look.font(TYPE_SMALL_MEDIUM))
                            .color(ink),
                    )
            })),
    )
}
