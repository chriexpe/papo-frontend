//! Draws the sidebar (`docs/design.md` §3, Narrow windows): the real rail and the channel or
//! Direct pane, docked beside the conversation or open over it, and the pill it folds into at
//! the header's left. Pure: reads the shell.
//!
//! Folded, the pill shows what the sidebar shows (the selected server's picture and name,
//! Direct, or no server yet); under 520 pt only its picture, keeping its full spoken name.
//! Open, the sidebar stands over the dimmed conversation as a modal: Escape or a press on the
//! dimmed part closes it, the keyboard going back to the pill; the menus and cards that grow
//! from inside it stay on top of it, each closing first.
//!
//! When it shows and what closes it are `sidebar`'s; the panes' own views are `rail`'s,
//! `channel_pane`'s and `direct_pane`'s.

use rune::{El, HasPopup, Transition, el, icon, row, text};

use super::Shell;
use crate::channel_pane::avatar;
use crate::design::{
    FOCUS_RING_PT, HEADER_PILL_HEIGHT, Look, PANE_EDGE_PT, PILL_AVATAR_PT, RADIUS_CONTROL,
    RADIUS_PILL, ROW_ICON_PT, SIDEBAR_PILL_NAME_MAX_PT, SPACE_LG, SPACE_SM, Surfaces,
    TYPE_BODY_STRONG,
};
use crate::icons::{CHEVRON_RIGHT, DIRECT};
use crate::sidebar::Shown;
use crate::tooltip::Tooltipped;
use crate::{channel_pane, direct_pane, rail, strings};

/// The folded sidebar's pill in the header, which opens it.
pub(crate) const OPENER_KEY: &str = "sidebar-opener";
/// The docked sidebar.
pub(crate) const SIDEBAR_KEY: &str = "sidebar";
/// The sidebar open over the conversation.
pub(crate) const SIDEBAR_OPEN_KEY: &str = "sidebar-open";

/// The docked sidebar, while it docks: the rail and the pane, each past a hairline.
pub(super) fn docked(shell: &Shell, look: &Look) -> Option<El> {
    (shell.sidebar_shown() == Shown::Docked).then(|| {
        sidebar(shell, look)
            .key(SIDEBAR_KEY)
            // Folding it hands the keyboard to its pill only if the keyboard was here.
            .on_focus_within_change(|shell: &mut Shell, within, tx| {
                shell.sidebar_focus_moved(within);
                tx.live_only();
            })
    })
}

/// The sidebar open over the dimmed conversation, while it is.
pub(super) fn open(shell: &Shell, look: &Look) -> Option<El> {
    if shell.sidebar_shown() != Shown::Open {
        return None;
    }
    let dim = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(look.palette.scrim)
        .a11y_hidden();
    let sidebar = sidebar(shell, look)
        .key(SIDEBAR_OPEN_KEY)
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .role("dialog")
        .label(strings::sidebar_title())
        // What is behind takes no hover or press; Escape or a press on the dimmed part closes
        // it, and the keyboard goes back to where it opened from (the pill, or wherever Ctrl+\
        // was pressed), unless the change that closed it asks for it elsewhere.
        .modal_tx(true, Shell::close_sidebar);
    // The holder stays out of the default opacity transition, as the members sheet's does; the
    // sidebar comes in an instant commit (`shell::sidebar`), as its panes' fades would put the
    // glass pills in an offscreen layer with no backdrop.
    Some(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .transition(Transition::identity())
            .child(dim)
            .child(sidebar),
    )
}

/// The rail and the pane beside it, each past the conversation's hairline.
fn sidebar(shell: &Shell, look: &Look) -> El {
    let edge = || el().w(PANE_EDGE_PT).h_full().fill(look.palette.line_subtle);
    row()
        .h_full()
        .fill(look.palette.surface_content)
        .child(rail::view(
            &shell.nav,
            &shell.icons,
            shell.call.call_server(),
            look,
        ))
        .child(edge())
        .child(side_pane(shell, look))
        .child(edge())
}

/// The pane beside the rail: Direct's list, or the selected server's channels.
fn side_pane(shell: &Shell, look: &Look) -> El {
    if shell.nav.direct_shown() {
        return direct_pane::view(shell, look);
    }
    channel_pane::view(
        &shell.nav,
        &shell.icons,
        &shell.avatar_photos(),
        &shell.card_facts(),
        &shell.call,
        shell.call_account_view(look),
        look,
    )
}

/// The folded sidebar's pill, at the header's left, while the sidebar is folded: the picture
/// and name of what the sidebar shows; only the picture on a compact window. Its spoken name is
/// always whole.
pub(super) fn opener(shell: &Shell, look: &Look) -> Option<El> {
    let shown = shell.sidebar_shown();
    if shown == Shown::Docked {
        return None;
    }
    let (face, name, spoken) = face(shell, look);
    // The picture sits as far in as from the pill's top: the compact pill is round.
    let inset = (look.space(HEADER_PILL_HEIGHT) - PILL_AVATAR_PT) / 2.0;
    let compact = shell.sidebar_compact();
    let words = (!compact).then(|| {
        text(name.clone())
            .font(look.font(TYPE_BODY_STRONG))
            .color(look.palette.text_primary)
            .max_lines(1)
            .max_w(SIDEBAR_PILL_NAME_MAX_PT)
            .a11y_hidden()
    });
    Some(
        row()
            .h(look.space(HEADER_PILL_HEIGHT))
            .pl(inset)
            .pr(if compact { inset } else { look.space(SPACE_LG) })
            .gap(look.space(SPACE_SM))
            .center_y()
            .radius(look.radius(RADIUS_PILL))
            .pill_surface(look)
            .role("button")
            .label(spoken)
            .described_tooltip::<Shell>(
                OPENER_KEY,
                strings::sidebar_title(),
                &[strings::shortcut_sidebar()],
            )
            .has_popup(HasPopup::Dialog)
            .expanded(shown == Shown::Open)
            .focusable(true)
            .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
            .hover(look.on_pill(look.palette.surface_pill_hover))
            .on_press_tx(Shell::sidebar_pill_pressed)
            .child(face)
            .children(words),
    )
}

/// The pill's picture, its name and its spoken name: the selected server, Direct, or no
/// server yet.
fn face(shell: &Shell, look: &Look) -> (El, String, String) {
    let named = |face: El, name: &str| (face, name.to_owned(), strings::sidebar_opener(name));
    if shell.nav.direct_shown() {
        return named(glyph(&DIRECT, look), strings::direct_title());
    }
    match shell.nav.selected() {
        Some(server) => {
            let image = shell.icons.get(&server.id).map(rune::Image::pixels);
            named(avatar(&server.name, image, look), &server.name)
        }
        None => (
            glyph(&CHEVRON_RIGHT, look),
            strings::rail_label().to_owned(),
            strings::sidebar_title().to_owned(),
        ),
    }
}

/// A glyph on the pill picture's neutral tile.
fn glyph(mark: &'static rune::Icon, look: &Look) -> El {
    el().size(PILL_AVATAR_PT, PILL_AVATAR_PT)
        .radius(look.radius(RADIUS_CONTROL))
        .center()
        .fill(look.palette.surface_hover)
        .a11y_hidden()
        .child(icon(mark, ROW_ICON_PT).color(look.palette.text_secondary))
}
