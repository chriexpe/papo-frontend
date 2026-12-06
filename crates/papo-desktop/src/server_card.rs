//! The server card (`docs/design.md` §8): the server pill grown downward
//! from its body. Under the pill's own row: "{n} online · {n} people", the
//! address with Copy, then Notifications, one row per text channel with its
//! mode (All messages, Mentions only, Off) and a last row, All channels,
//! that sets them all; then Mark all as read, and Remove server last.
//!
//! Owns the card's rows, their keys, keyboard and accessibility, and its
//! call's states (`call`). What the rows do (the modes' menu, the SDK
//! calls, removing) is the shell's (`shell/server_card`); the pill's own row
//! is `channel_pane`'s.

pub(crate) mod call;

use rune::{El, LoopSpec, col, el, icon, row, text};

use crate::account_switch::{choice, divider, section};
use crate::design::{
    Look, RADIUS_PILL, ROW_ICON_PT, SPACE_MD, SPACE_SM, SPINNER_PERIOD_S, Surfaces, TYPE_BODY,
    TYPE_CAPTION, TYPE_CAPTION_MEDIUM, TYPE_CODE,
};
use crate::icons::{CHECK, CHEVRON_RIGHT, COPY, SPINNER, TRASH};
use crate::server_list::{ChannelEntry, NotifyMode, ServerEntry};
use crate::shell::Shell;
use crate::shell::call_keys::HearsCallKeys;
use crate::strings;
use call::{CardRow, ModeTarget};

/// The element key of the grown card (the pill's own row keeps
/// `channel_pane::SERVER_CARD_KEY`).
pub(crate) const GROWN_CARD_KEY: &str = "server-card-grown";
/// The element key of the address's Copy.
pub(crate) const COPY_ADDRESS_KEY: &str = "card-copy-address";
/// The element key of All channels.
pub(crate) const ALL_CHANNELS_KEY: &str = "card-all-channels";
/// The element key of Mark all as read.
pub(crate) const MARK_READ_KEY: &str = "card-mark-read";
/// The element key of Remove server.
pub(crate) const REMOVE_KEY: &str = "card-remove";

/// The element key of a channel's mode row.
pub(crate) fn channel_mode_key(channel: &str) -> String {
    format!("card-channel-{channel}")
}

/// The element key of a mode row.
pub(crate) fn mode_key(target: &ModeTarget) -> String {
    match target {
        ModeTarget::Channel(channel) => channel_mode_key(channel),
        ModeTarget::AllChannels => ALL_CHANNELS_KEY.to_owned(),
    }
}

/// What the card shows beyond the server: the shell's part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CardFacts {
    /// How many of its people are online, while the account's connection
    /// says.
    pub(crate) online: Option<u64>,
    /// The address's Copy reads "Copied".
    pub(crate) address_copied: bool,
    /// The row whose call is in flight.
    pub(crate) waiting: Option<CardRow>,
    /// The row whose call failed, with its danger line.
    pub(crate) failed: Option<CardRow>,
    /// The account may use a server settings page: the pill's ⚙ shows.
    pub(crate) settings_allowed: bool,
}

/// The mode All channels shows: the channels' one mode, else none (they
/// differ, or none is known).
pub(crate) fn all_channels_mode(channels: &[ChannelEntry]) -> Option<NotifyMode> {
    let mut modes = channels.iter().map(|channel| channel.notify);
    let first = modes.next()??;
    modes.all(|mode| mode == Some(first)).then_some(first)
}

/// The server pill grown: `pill_row` on top, then the card's blocks. Pinned
/// over the top of the channel pane, as the accounts are. Escape or a click
/// outside closes it.
pub(crate) fn grown(server: &ServerEntry, pill_row: El, facts: &CardFacts, look: &Look) -> El {
    card(server, pill_row, facts, look)
        .key(GROWN_CARD_KEY)
        .pin(
            Some(look.space(SPACE_MD)),
            Some(look.space(SPACE_MD)),
            Some(look.space(SPACE_MD)),
            None,
        )
        .role("dialog")
        .label(server.name.as_str())
        .modal(true, Shell::close_card)
        .hearing_call_keys()
}

/// The card as Server settings › Overview previews it (§8: read-only, what others see): the
/// same blocks in the page's flow, an example of the server's own card that takes no press.
pub(crate) fn preview(server: &ServerEntry, pill_row: El, facts: &CardFacts, look: &Look) -> El {
    card(server, pill_row, facts, look)
        .key("server-card-preview")
        .w_full()
        .role("group")
        .label(server.name.as_str())
        .inert()
}

/// The card's surface and blocks: `pill_row` on top, then what the server says, its channels'
/// notifications and the actions.
fn card(server: &ServerEntry, pill_row: El, facts: &CardFacts, look: &Look) -> El {
    let mut card = col()
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .child(pill_row)
        .child(divider(look))
        .child(about(server, facts, look));
    if !server.channels.is_empty() {
        card = card
            .child(divider(look))
            .child(notifications(server, facts, look));
    }
    card.child(divider(look)).child(actions(facts, look))
}

/// The people line and the address with Copy.
fn about(server: &ServerEntry, facts: &CardFacts, look: &Look) -> El {
    let mut block = section(look);
    if let (Some(online), Some(people)) = (facts.online, server.people) {
        block = block.child(
            el().w_full()
                .px(look.space(SPACE_MD))
                .pb(look.space(SPACE_SM))
                .child(
                    text(strings::server_people(online, people))
                        .font(look.font(TYPE_CAPTION))
                        .color(look.palette.text_muted)
                        .max_lines(1),
                ),
        );
    }
    let (copy_icon, copy_label) = if facts.address_copied {
        (&CHECK, strings::address_copied())
    } else {
        (&COPY, strings::copy_address())
    };
    let address = text(server.address.as_str())
        .font(look.font(TYPE_CODE))
        .color(look.palette.text_secondary)
        .max_lines(1)
        .grow(1.0)
        .min_w(0.0)
        .a11y_hidden();
    let copy = choice(COPY_ADDRESS_KEY.to_owned(), look)
        .role("button")
        .label(strings::badge_labelled(copy_label, &server.address))
        .on_press_tx(|shell: &mut Shell, tx| shell.copy_server_address(tx))
        .child(address)
        .child(
            icon(copy_icon, ROW_ICON_PT)
                .color(look.palette.text_secondary)
                .a11y_hidden(),
        );
    block.child(copy)
}

/// Notifications: each text channel's mode, then All channels.
fn notifications(server: &ServerEntry, facts: &CardFacts, look: &Look) -> El {
    let title = strings::server_card_notifications();
    let caption = el()
        .w_full()
        .px(look.space(SPACE_MD))
        .pb(look.space(SPACE_SM))
        .child(
            // Written in capitals, as the accounts' caption is.
            text(title.to_uppercase())
                .font(look.font(TYPE_CAPTION_MEDIUM))
                .color(look.palette.text_muted)
                .max_lines(1)
                .a11y_hidden(),
        );
    let rows = server.channels.iter().map(|channel| {
        mode_row(
            ModeTarget::Channel(channel.id.clone()),
            Some(crate::channel_pane::channel_mark(channel)),
            &channel.name,
            channel.notify,
            facts,
            look,
        )
    });
    let all = mode_row(
        ModeTarget::AllChannels,
        None,
        strings::all_channels(),
        all_channels_mode(&server.channels),
        facts,
        look,
    );
    section(look).child(caption).child(
        col()
            .w_full()
            .role("group")
            .label(title)
            .focus_group()
            .children(rows)
            .child(all),
    )
}

/// A channel's (or All channels') mode: its name, the mode and ›, which
/// opens the modes beside the row. While its call is in flight the row
/// waits; a failure shows one danger line under it.
fn mode_row(
    target: ModeTarget,
    mark: Option<&'static rune::Icon>,
    name: &str,
    mode: Option<NotifyMode>,
    facts: &CardFacts,
    look: &Look,
) -> El {
    let value = mode.map_or(strings::notify_mode_mixed(), strings::notify_mode);
    let row_of = CardRow::Mode(target.clone());
    let glyph = match mark {
        Some(mark) => icon(mark, ROW_ICON_PT)
            .color(look.palette.text_secondary)
            .a11y_hidden(),
        None => el().w(ROW_ICON_PT),
    };
    let key = mode_key(&target);
    let mut line = choice(key.clone(), look)
        .role("button")
        .label(strings::badge_labelled(name, value))
        .has_popup(rune::HasPopup::Menu)
        .child(glyph)
        .child(
            text(name)
                .font(look.font(TYPE_BODY))
                .color(look.palette.text_primary)
                .max_lines(1)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(value)
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_muted)
                .max_lines(1),
        );
    if facts.waiting.as_ref() == Some(&row_of) {
        line = line.child(spinner(look));
    } else {
        line = line
            .on_press(move |shell: &mut Shell| shell.open_mode_menu(&target, &key))
            .child(
                icon(&CHEVRON_RIGHT, ROW_ICON_PT)
                    .color(look.palette.text_muted)
                    .a11y_hidden(),
            );
    }
    with_failure(
        line,
        facts.failed.as_ref() == Some(&row_of),
        strings::settings_save_failed(),
        look,
    )
}

/// Mark all as read, then Remove server in `danger`, last.
fn actions(facts: &CardFacts, look: &Look) -> El {
    let mut mark = choice(MARK_READ_KEY.to_owned(), look)
        .role("button")
        .label(strings::mark_all_read())
        .child(el().w(ROW_ICON_PT))
        .child(
            text(strings::mark_all_read())
                .font(look.font(TYPE_BODY))
                .color(look.palette.text_primary)
                .max_lines(1)
                .grow(1.0)
                .min_w(0.0),
        );
    mark = if facts.waiting == Some(CardRow::MarkRead) {
        mark.child(spinner(look))
    } else {
        mark.on_press(Shell::mark_server_read)
    };
    let remove = choice(REMOVE_KEY.to_owned(), look)
        .role("button")
        .label(strings::remove_server())
        .on_press(Shell::remove_card_server)
        .child(
            icon(&TRASH, ROW_ICON_PT)
                .color(look.palette.danger)
                .a11y_hidden(),
        )
        .child(
            text(strings::remove_server())
                .font(look.font(TYPE_BODY))
                .color(look.palette.danger)
                .max_lines(1),
        );
    section(look)
        .child(with_failure(
            mark,
            facts.failed == Some(CardRow::MarkRead),
            strings::mark_all_read_failed(),
            look,
        ))
        .child(remove)
}

/// `line`, with `message` in `danger` under it when `failed`.
fn with_failure(line: El, failed: bool, message: &str, look: &Look) -> El {
    if !failed {
        return line;
    }
    col().w_full().child(line).child(
        row()
            .w_full()
            .px(look.space(SPACE_MD))
            .pb(look.space(SPACE_SM))
            .child(
                text(message)
                    .font(look.font(TYPE_CAPTION))
                    .color(look.palette.danger)
                    .role("alert"),
            ),
    )
}

/// The small turning ring of a row whose call is in flight.
fn spinner(look: &Look) -> El {
    icon(&SPINNER, ROW_ICON_PT)
        .color(look.palette.text_muted)
        .looping(LoopSpec::rotation(SPINNER_PERIOD_S))
        .a11y_hidden()
}

#[cfg(test)]
mod tests {
    //! What All channels shows.

    use super::*;
    use crate::badges::Badge;

    fn channels(modes: &[Option<NotifyMode>]) -> Vec<ChannelEntry> {
        modes
            .iter()
            .enumerate()
            .map(|(index, mode)| ChannelEntry {
                id: index.to_string(),
                name: format!("c{index}"),
                topic: None,
                badge: Badge::default(),
                notify: *mode,
                call: false,
            })
            .collect()
    }

    #[test]
    fn all_channels_shows_their_one_mode_else_none() {
        let off = Some(NotifyMode::Off);
        assert_eq!(all_channels_mode(&channels(&[off, off])), off);
        let mixed = channels(&[off, Some(NotifyMode::All)]);
        assert_eq!(all_channels_mode(&mixed), None);
        assert_eq!(all_channels_mode(&channels(&[None, None])), None);
        assert_eq!(all_channels_mode(&[]), None);
    }
}
