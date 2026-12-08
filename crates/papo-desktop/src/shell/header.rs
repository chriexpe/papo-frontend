//! Draws the conversation's header (`docs/design.md` §3): the title pill on
//! the left and the actions pill on the right (🔍, 📌 and 👥 for the members
//! pane, or in a DM the person button), floating over the timeline's top.
//!
//! While you are in a call, the call pill sits one gap after the title
//! pill (§17.3), in every conversation but the call's own channel.
//!
//! While the sidebar is folded (§3, Narrow windows), its server pill leads
//! the header, one gap before the title; it shows even with no conversation.
//!
//! Owns the header's layout and the header buttons' shared shape; the
//! panels they open are `search_panel`'s and `pins_panel`'s, the call
//! pill `call_pill`'s.

use rune::{Cx, El, Transition, col, icon, row};

use super::Shell;
use super::pins::PINS_BUTTON_KEY;
use super::title::Title;
use crate::design::{
    FOCUS_RING_PT, HEADER_PILL_HEIGHT, Look, PILL_BUTTON_PT, PILL_ICON_PT, RADIUS_PILL, SPACE_LG,
    SPACE_SM, Surfaces,
};
use crate::strings;
use crate::tooltip::Tooltipped;

/// The element key of the header's row of pills.
pub(super) const HEADER_PILLS_KEY: &str = "header-pills";
/// The element key of the actions pill.
pub(super) const ACTIONS_PILL_KEY: &str = "actions-pill";
/// The element key of 👥, which the members sheet grows from.
pub(crate) const MEMBERS_BUTTON_KEY: &str = "members-button";

/// The header over the conversation: the folded sidebar's pill, the title
/// pill, the call pill and the actions pill, and under them a call channel's
/// stage (§17.2), which the rows make room for as for the pills. None while
/// nothing shows.
pub(super) fn header(shell: &Shell, title: &Title<'_>, look: &Look, cx: &Cx<Shell>) -> Option<El> {
    let stage = shell.stage(look);
    // The header's room is read only while a call pill shows.
    let call = shell
        .floating_pill()
        .is_some()
        .then(|| super::call_pill::pill_room(shell, cx, look))
        .and_then(|room| shell.call_pill_view(&room, look));
    // Folded, the sidebar's pill keeps the navigation reachable from any state.
    let opener = super::sidebar_view::opener(shell, look);
    // A call channel's stage shows even before (or without) its conversation: the call isn't
    // the timeline's; so do the call pill and the sidebar's pill.
    if shell.tabs.shown().is_none() {
        if stage.is_none() && call.is_none() && opener.is_none() {
            return None;
        }
        let pills = (opener.is_some() || call.is_some())
            .then(|| pills_row(look).children(opener).children(call));
        return Some(header_column(pills, stage));
    }
    let topic = matches!(title, Title::Channel { .. })
        .then(|| shell.shown_topic())
        .flatten();
    let strip = topic
        .filter(|_| shell.strip_shown())
        .map(|topic| shell.strip(topic, look));
    let title_pill = super::title::pill(title, strip, topic.is_some(), look);
    // An open panel takes the actions pill's place.
    let panel_open = shell.shown_pins_panel().is_some() || shell.shown_search().is_some();
    let people = match dm_profile(shell, title) {
        Some(shown) => People::Profile(shown),
        None if shell.members_server().is_some() => People::Members(shell.members_shown()),
        None => People::None,
    };
    let actions = (!panel_open).then(|| actions_pill(false, people, look));
    // The sidebar's pill leads, and the call pill follows the title pill; the title shrinks
    // before either does.
    let left = if opener.is_some() || call.is_some() {
        row()
            .shrink()
            .min_w(0.0)
            .gap(look.space(SPACE_LG))
            .center_y()
            .children(opener)
            .child(title_pill)
            .children(call)
    } else {
        title_pill
    };
    let pills = pills_row(look)
        .on_layout(|shell: &mut Shell, rect: [f32; 4]| shell.header_measured(rect))
        .justify_between()
        .child(left)
        .children(actions);
    Some(header_column(Some(pills), stage))
}

/// The header's row of pills.
fn pills_row(look: &Look) -> El {
    row()
        .key(HEADER_PILLS_KEY)
        .w_full()
        .px(look.space(SPACE_LG))
        .pt(look.space(SPACE_LG))
        // A title pill stretched by its description stops one gap before
        // the actions pill.
        .gap(look.space(SPACE_LG))
        .center_y()
}

/// The header's column: the pills, then the stage.
fn header_column(pills: Option<El>, stage: Option<El>) -> El {
    col()
        .key("conversation-header")
        .w_full()
        .transition(Transition::identity())
        .children(pills)
        .children(stage)
}

/// In a DM, whether its profile pane shows: the person button is there.
fn dm_profile(shell: &Shell, title: &Title<'_>) -> Option<bool> {
    matches!(title, Title::Direct { .. }).then_some(shell.layout.dm_profile())
}

/// The actions pill's last button: 👥 in a server's channel, the person
/// button in a DM, each with whether what it shows is shown.
#[derive(Clone, Copy)]
enum People {
    Members(bool),
    Profile(bool),
    None,
}

/// The actions pill: 🔍, 📌 (in the accent while its panel is open) and 👥,
/// or in a DM the person button.
fn actions_pill(open: bool, people: People, look: &Look) -> El {
    row()
        .key(ACTIONS_PILL_KEY)
        .h(look.space(HEADER_PILL_HEIGHT))
        .px(look.space(SPACE_SM))
        .center_y()
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .role("toolbar")
        .label(strings::header_actions())
        .child(super::search_panel::search_button(false, look))
        .child(pins_button(open, look))
        .children(match people {
            People::Members(shown) => Some(members_button(shown, look)),
            People::Profile(shown) => Some(super::profile_pane::button(shown, look)),
            People::None => None,
        })
}

/// 👥, in the accent while the members pane or its sheet shows.
fn members_button(shown: bool, look: &Look) -> El {
    let tone = if shown {
        look.palette.accent
    } else {
        look.palette.text_secondary
    };
    row()
        .size(PILL_BUTTON_PT, PILL_BUTTON_PT)
        .center()
        .radius(header_button_radius(look))
        .role("button")
        .label(strings::members_title())
        .tooltip::<Shell>(
            MEMBERS_BUTTON_KEY,
            strings::members_title(),
            &[strings::shortcut_profile()],
        )
        .expanded(shown)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .hover(look.on_pill(look.palette.surface_pill_hover))
        .on_press_tx(Shell::toggle_members)
        .child(icon(&crate::icons::MEMBERS, PILL_ICON_PT).color(tone))
}

/// The corner radius of a button on the actions pill or a panel's head
/// (🔍, 📌, the person button, the search's ✕): concentric with the pill
/// or panel. The corner's gap is the smaller of the side padding and the
/// space above the button.
pub(super) fn header_button_radius(look: &Look) -> f32 {
    let above_pt = (look.space(HEADER_PILL_HEIGHT) - PILL_BUTTON_PT) / 2.0;
    Look::nested_radius(look.radius(RADIUS_PILL), look.space(SPACE_SM).min(above_pt))
}

pub(super) fn pins_button(open: bool, look: &Look) -> El {
    let tone = if open {
        look.palette.accent
    } else {
        look.palette.text_secondary
    };
    row()
        .size(PILL_BUTTON_PT, PILL_BUTTON_PT)
        .center()
        .radius(header_button_radius(look))
        .role("button")
        .label(strings::pins_title())
        .tooltip::<Shell>(
            PINS_BUTTON_KEY,
            strings::pins_title(),
            &[strings::shortcut_pins()],
        )
        .expanded(open)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .hover(look.on_pill(look.palette.surface_pill_hover))
        .on_press_tx(|shell: &mut Shell, tx| shell.pins_pressed(false, tx))
        .child(icon(&crate::icons::PIN, PILL_ICON_PT).color(tone))
}
