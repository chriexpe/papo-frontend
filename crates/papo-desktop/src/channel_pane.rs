//! Draws the channel pane (`docs/design.md` §3, §8): the selected server's
//! pill (`pills`: its card, ⇄ for its accounts, ⚙), its channels in the
//! server's order, call channels among them with who is in each
//! (`participants`, §17.1), and the account pill at the foot. Pure: reads the
//! navigation and call state.
//!
//! Owns the pane's look and its keyboard and accessibility: the channels are
//! one list the arrows move through, with the selected one as its Tab stop.
//! What a channel shows is D3's. An unread row is bold with a dot at its
//! end, and mentions take the dot's place as a red badge.

use std::collections::HashMap;

use papo_sdk::{ServerId, Uuid};
use rune::{Color, El, Icon, Image, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::account_switch;
use crate::avatar_photos::AvatarPhotos;
use crate::badges::{Badge, mention_pill};
use crate::call::CallState;
use crate::design::{
    CHANNEL_ROW_HEIGHT_PT, FOCUS_RING_PT, Look, PANE_PILL_HEIGHT, RADIUS_CONTROL, ROW_ICON_PT,
    SIDEBAR_WIDTH_PT, SPACE_LG, SPACE_MD, SPACE_SM, Surfaces, TYPE_BODY, TYPE_BODY_MEDIUM,
    TYPE_BODY_STRONG, TYPE_CAPTION, TYPE_CAPTION_MEDIUM, UNREAD_DOT_PT,
};
use crate::icons::{HASH, SPEAKER};
use crate::navigation::Navigation;
use crate::server_card::CardFacts;
use crate::server_list::{ChannelEntry, ServerEntry};
use crate::shell::Shell;
use crate::strings;

/// The element key of the server card, which its menu grows from.
pub(crate) const SERVER_CARD_KEY: &str = "server-card";
/// The element key of the server card's ⚙.
pub(crate) const SERVER_OPTIONS_KEY: &str = "server-options";
/// The element key of the server pill's ⇄, which opens its accounts.
pub(crate) const SWITCH_ACCOUNT_KEY: &str = "switch-account";
/// The element key of the server pill's body, which opens its card.
pub(crate) const SERVER_BODY_KEY: &str = "server-body";

mod participants;
mod pills;

#[cfg(test)]
pub(crate) use participants::participant_key;
use pills::{Grown, accounts_badge, server_row};
pub(crate) use pills::{
    account_pill, avatar, chrome, own_photo, pill_button_radius, pill_row, switch_button,
};

/// A channel's mark: `speaker` for a call channel, `#` for the others (§17.1).
pub(crate) fn channel_mark(channel: &ChannelEntry) -> &'static Icon {
    if channel.call { &SPEAKER } else { &HASH }
}

/// The element key of a channel's row.
pub(crate) fn channel_key(channel: &str) -> String {
    format!("channel-{channel}")
}

/// The pane for the selected server; empty when there is none.
pub(crate) fn view(
    nav: &Navigation,
    icons: &HashMap<ServerId, Image>,
    photos: &AvatarPhotos,
    card: &CardFacts,
    calls: &CallState,
    call_pill: Option<El>,
    look: &Look,
) -> El {
    let pane = col()
        .key("channel-pane")
        .role("navigation")
        .label(strings::channels_label())
        .w(SIDEBAR_WIDTH_PT)
        .h_full()
        .padding(look.space(SPACE_MD))
        .gap(look.space(SPACE_SM))
        .chrome_fill(&look.palette.sidebar_fill);
    let Some(server) = nav.selected() else {
        return pane;
    };
    let grown_into = if nav.accounts_open() {
        Grown::Accounts
    } else if nav.card_open() {
        Grown::Card
    } else {
        Grown::Nothing
    };
    let server_row = server_row(
        server,
        icons.get(&server.id),
        grown_into,
        accounts_badge(nav, server),
        card.settings_allowed,
        look,
    )
    .key(SERVER_CARD_KEY);
    // The pill grows over the channels; the spacer holds its place, so they
    // stay where they were.
    let spacer = || el().w_full().h(look.space(PANE_PILL_HEIGHT));
    let (head, grown) = match grown_into {
        Grown::Accounts => (
            spacer(),
            Some(account_switch::grown(server, server_row, photos, look)),
        ),
        Grown::Card => (
            spacer(),
            Some(crate::server_card::grown(server, server_row, card, look)),
        ),
        Grown::Nothing => (chrome(server_row, look), None),
    };
    let mut pane = pane.child(head).child(channels(
        server,
        nav.selected_channel(),
        calls,
        photos,
        look,
    ));
    // The call pill above the account (§17.3), one gap over it.
    pane = pane.children(call_pill);
    if let Some(account) = &server.account {
        pane = pane.child(account_pill(account, photos, None, look));
    }
    // Last, so it draws over the channels and the account pill.
    if let Some(grown) = grown {
        pane = pane.child(grown);
    }
    pane
}

/// The channels, as one list the arrows move through, each call channel with who is in it;
/// it scrolls when the server has more than fit.
fn channels(
    server: &ServerEntry,
    selected: Option<&str>,
    calls: &CallState,
    photos: &AvatarPhotos,
    look: &Look,
) -> El {
    let account = server.account.as_ref().map(|account| account.id);
    let mut rows = Vec::new();
    for channel in &server.channels {
        let people = match (channel.call, account, Uuid::parse_str(&channel.id)) {
            (true, Some(account), Ok(id)) => calls.people(account, id),
            _ => Vec::new(),
        };
        let is_selected = selected == Some(channel.id.as_str());
        let id = channel.id.clone();
        rows.push(
            channel_row(channel, people.len(), is_selected, look)
                .on_press_tx(move |shell: &mut Shell, tx| shell.select_channel(&id, tx)),
        );
        if let Some(account) = account.filter(|_| !people.is_empty()) {
            rows.extend(participants::rows(
                account,
                &channel.id,
                &people,
                photos,
                look,
            ));
        }
    }
    let label = strings::channels_group();
    // No heading over nothing.
    let group = (!rows.is_empty()).then(|| {
        col()
            .w_full()
            .role("group")
            .label(label)
            .child(group_label(label, look))
            .children(rows)
    });
    let list = col()
        .key("channels")
        .w_full()
        .role("listbox")
        .label(strings::channels_label())
        .focus_group()
        .children(group);
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        // A scroll here is work outside a header panel; it scrolls as usual.
        .on_wheel(|shell: &mut Shell, _wheel, _tx| {
            shell.worked_outside();
            false
        })
        .child(list)
}

/// A group's label, as the catalog writes it (in capitals); the group
/// itself carries it for assistive technology.
fn group_label(label: &str, look: &Look) -> El {
    el().pt(look.space(SPACE_LG))
        .pb(look.space(SPACE_SM))
        .px(look.space(SPACE_MD))
        .child(
            text(label)
                .font(look.font(TYPE_CAPTION_MEDIUM))
                .color(look.palette.text_muted)
                .a11y_hidden(),
        )
}

/// A channel's row; a call channel's counts everyone in it after its name. What a press does
/// is the caller's.
pub(crate) fn channel_row(
    channel: &ChannelEntry,
    in_call: usize,
    selected: bool,
    look: &Look,
) -> El {
    let mark = channel_mark(channel);
    let (style, color) = row_name(channel.badge, selected, look);
    let mark_color = if selected {
        look.palette.accent
    } else {
        look.palette.text_muted
    };
    let mut row_el = row()
        .key(channel_key(&channel.id))
        .w_full()
        .h(CHANNEL_ROW_HEIGHT_PT)
        .px(look.space(SPACE_MD))
        .gap(look.space(SPACE_SM))
        .center_y()
        .radius(look.radius(RADIUS_CONTROL))
        .hover(look.palette.surface_hover)
        .role("option")
        .label(row_label(channel, in_call))
        .focusable(true)
        .focus_selected(selected)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .child(icon(mark, ROW_ICON_PT).color(mark_color).a11y_hidden())
        .child(
            text(channel.name.as_str())
                .font(style)
                .color(color)
                .max_lines(1)
                .grow(1.0)
                .min_w(0.0),
        );
    if selected {
        row_el = row_el.fill(look.palette.surface_selected);
    }
    let count = (in_call > 0).then(|| {
        text(in_call.to_string())
            .font(look.font(TYPE_CAPTION))
            .color(look.palette.text_muted)
            .a11y_hidden()
    });
    row_el
        .children(count)
        .children(row_badge(channel.badge, look))
}

/// A channel row's spoken name: its badge's, then how many are in its call.
fn row_label(channel: &ChannelEntry, in_call: usize) -> String {
    let name = if in_call > 0 {
        strings::call_channel_label(&channel.name, in_call)
    } else {
        channel.name.clone()
    };
    channel.badge.label(&name)
}

/// How a channel's or a conversation's name reads on its row: unread wins
/// the weight (600), selection keeps its colours (500, primary), else
/// regular in `text.secondary`.
pub(crate) fn row_name(badge: Badge, selected: bool, look: &Look) -> (TextStyle, Color) {
    if badge.is_unread() {
        (look.font(TYPE_BODY_STRONG), look.palette.text_primary)
    } else if selected {
        (look.font(TYPE_BODY_MEDIUM), look.palette.text_primary)
    } else {
        (look.font(TYPE_BODY), look.palette.text_secondary)
    }
}

/// A row's end: the mention pill, else the unread dot, else nothing.
pub(crate) fn row_badge(badge: Badge, look: &Look) -> Option<El> {
    if let Some(count) = badge.mentions() {
        return Some(mention_pill(count, None, look));
    }
    badge.is_unread().then(|| {
        el().size(UNREAD_DOT_PT, UNREAD_DOT_PT)
            .radius(UNREAD_DOT_PT / 2.0)
            .fill(look.palette.text_primary)
            .a11y_hidden()
    })
}

/// The showroom's channel pane (`docs/design.md` §7, the first-run step): the pane's own server
/// pill, channel rows and account pill for the sample server, in the look being chosen. Only its
/// text channels take a press, and it switches the showroom's channel (`selected`); the rest is
/// an example, inert.
pub(crate) fn sample(
    server: &ServerEntry,
    icon: Option<&Image>,
    selected: &str,
    look: &Look,
) -> El {
    let server_pill = chrome(
        server_row(server, icon, Grown::Nothing, Badge::default(), false, look),
        look,
    )
    .inert();
    let rows = server.channels.iter().map(|channel| {
        let row = channel_row(channel, 0, channel.id == selected, look);
        match Uuid::parse_str(&channel.id) {
            Ok(id) if !channel.call => {
                row.on_press(move |shell: &mut Shell| shell.showroom_channel(id))
            }
            _ => row.inert(),
        }
    });
    let label = strings::channels_group();
    let list = col()
        .key("channels")
        .w_full()
        .role("listbox")
        .label(strings::channels_label())
        .focus_group()
        .child(
            col()
                .w_full()
                .role("group")
                .label(label)
                .child(group_label(label, look))
                .children(rows),
        );
    let mut pane = col()
        .key("channel-pane")
        .role("navigation")
        .label(strings::channels_label())
        .w(SIDEBAR_WIDTH_PT)
        .h_full()
        .padding(look.space(SPACE_MD))
        .gap(look.space(SPACE_SM))
        .chrome_fill(&look.palette.sidebar_fill)
        .child(server_pill)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        );
    if let Some(account) = &server.account {
        pane = pane.child(account_pill(account, &AvatarPhotos::default(), None, look).inert());
    }
    pane
}

/// Server settings › Overview's preview (§8): server `server`'s card as the pill grows it, with
/// its pill on top, read-only.
pub(crate) fn card_preview(
    server: &ServerEntry,
    icon: Option<&Image>,
    card: &CardFacts,
    look: &Look,
) -> El {
    let pill = server_row(server, icon, Grown::Card, Badge::default(), false, look);
    crate::server_card::preview(server, pill, card, look)
}
