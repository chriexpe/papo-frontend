//! The channel pane's two pills (`docs/design.md` §8): the server pill
//! (its body, which grows the card; ⇄, which grows the accounts; ⚙) and the
//! account pill at the foot, with the pieces Direct's pills share.
//!
//! Owns the pills' rows and buttons; what grows from them is
//! `server_card`'s and `account_switch`'s.

use rune::{El, Icon, Image, Pixels, col, el, icon, row, text};

use crate::avatar_photos::{AvatarPhoto, AvatarPhotos};

use crate::badges::{Badge, mention_pill};
use crate::design::{
    CORNER_MARKER_OVERHANG_PT, FOCUS_RING_PT, Look, PANE_PILL_HEIGHT, PILL_AVATAR_PT,
    PILL_BUTTON_PT, PILL_ICON_PT, RADIUS_CONTROL, RADIUS_PILL, SPACE_LG, SPACE_MD, Surfaces,
    TYPE_BODY_MEDIUM, TYPE_CAPTION, TYPE_CAPTION_MEDIUM, TYPE_TITLE, UNREAD_DOT_PT,
};
use crate::icons::{GEAR, SWITCH};
use crate::navigation::Navigation;
use crate::rail::initial;
use crate::server_list::{AccountEntry, ServerEntry};
use crate::shell::Shell;
use crate::strings;

use super::{SERVER_BODY_KEY, SERVER_OPTIONS_KEY, SWITCH_ACCOUNT_KEY};

/// What the server pill has grown into, if anything.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Grown {
    Nothing,
    Accounts,
    Card,
}

/// The server pill's row: its body (the avatar and names), which opens its
/// card, then ⇄ and ⚙.
pub(super) fn server_row(
    server: &ServerEntry,
    image: Option<&Image>,
    grown: Grown,
    badge: Badge,
    settings: bool,
    look: &Look,
) -> El {
    let mut names = col().grow(1.0).min_w(0.0).child(
        text(server.name.as_str())
            .font(look.font(TYPE_TITLE))
            .color(look.palette.text_primary)
            .max_lines(1),
    );
    if let Some(owner) = &server.owner {
        names = names.child(
            text(strings::server_owner(owner))
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_muted)
                .max_lines(1),
        );
    }
    // ⚙ opens server settings, and shows only when a page of them is allowed (Christian,
    // 2026-12-03); Remove server stays on the card and the tile's menu.
    let options = settings.then(|| {
        pill_button(SERVER_OPTIONS_KEY, &GEAR, look)
            .label(strings::server_settings_title())
            .on_press_tx(Shell::toggle_server_settings)
    });
    let body = row()
        .key(SERVER_BODY_KEY)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(look.space(SPACE_MD))
        .center_y()
        .role("button")
        .label(server.name.as_str())
        .has_popup(rune::HasPopup::Dialog)
        .expanded(grown == Grown::Card)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .radius(pill_button_radius(look))
        .on_press_tx(Shell::toggle_card)
        .child(avatar(&server.name, image.map(Image::pixels), look))
        .child(names);
    pill_row(look)
        .child(body)
        .child(switch_button(
            SWITCH_ACCOUNT_KEY,
            badge,
            grown == Grown::Accounts,
            Shell::toggle_accounts,
            look,
        ))
        .children(options)
}

/// What the accounts on `server` have unread, all of them together: the
/// marker on its ⇄.
pub(super) fn accounts_badge(nav: &Navigation, server: &ServerEntry) -> Badge {
    let badges = &nav.servers().account_badges;
    Badge::sum(
        server
            .accounts
            .iter()
            .filter_map(|account| badges.get(&account.id).copied()),
    )
}

/// ⇄ (`key`): opens accounts and closes them again while they show,
/// carrying `badge`, what those accounts have unread, on its corner.
pub(crate) fn switch_button(
    key: &'static str,
    badge: Badge,
    open: bool,
    toggle: fn(&mut Shell, &mut rune::Tx),
    look: &Look,
) -> El {
    let mut button = pill_button(key, &SWITCH, look)
        .label(badge.label(strings::switch_account()))
        .expanded(open)
        .on_press_tx(toggle);
    if open {
        button = button.fill(look.on_pill(look.palette.surface_pill_selected));
    } else if let Some(marker) = corner_marker(badge, look) {
        button = button.child(marker);
    }
    button
}

/// What a badge shows on a button's top-right corner: the mention count,
/// ringed in the pill's surface, else the unread dot.
fn corner_marker(badge: Badge, look: &Look) -> Option<El> {
    let pinned = |marker: El| {
        marker.pin(
            None,
            Some(-CORNER_MARKER_OVERHANG_PT),
            Some(-CORNER_MARKER_OVERHANG_PT),
            None,
        )
    };
    if let Some(count) = badge.mentions() {
        return Some(pinned(mention_pill(
            count,
            Some(look.palette.surface_pill),
            look,
        )));
    }
    badge.is_unread().then(|| {
        pinned(
            el().size(UNREAD_DOT_PT, UNREAD_DOT_PT)
                .radius(UNREAD_DOT_PT / 2.0)
                .fill(look.palette.text_primary)
                .a11y_hidden(),
        )
    })
}

/// A square icon button on a pill: ⇄ or ⚙.
fn pill_button(key: &'static str, glyph: &'static Icon, look: &Look) -> El {
    row()
        .key(key)
        .size(PILL_BUTTON_PT, PILL_BUTTON_PT)
        .center()
        .radius(pill_button_radius(look))
        .hover(look.on_pill(look.palette.surface_pill_hover))
        .role("button")
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .child(icon(glyph, PILL_ICON_PT).color(look.palette.text_secondary))
}

/// The corner radius of a button on a pane pill (⇄, ⚙, Direct's New
/// message and Blocked): concentric with the pill. The corner's gap is the
/// smaller of the pill's side padding and the space above the button.
pub(crate) fn pill_button_radius(look: &Look) -> f32 {
    let above_pt = (look.space(PANE_PILL_HEIGHT) - PILL_BUTTON_PT) / 2.0;
    Look::nested_radius(look.radius(RADIUS_PILL), look.space(SPACE_LG).min(above_pt))
}

/// The account pill: the account's avatar, name and handle, then
/// `trailing` (Direct's ⇄) and ⚙, which opens the settings panel
/// (`docs/design.md` §8).
pub(crate) fn account_pill(
    account: &AccountEntry,
    photos: &AvatarPhotos,
    trailing: Option<El>,
    look: &Look,
) -> El {
    let settings = pill_button(crate::settings::SETTINGS_BUTTON_KEY, &GEAR, look)
        .label(strings::settings_title())
        .on_press_tx(|shell: &mut Shell, tx| shell.toggle_settings(tx));
    let names = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(account.name.as_str())
                .font(look.font(TYPE_BODY_MEDIUM))
                .color(look.palette.text_primary)
                .max_lines(1),
        )
        .child(
            text(strings::account_handle(&account.username))
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_muted)
                .max_lines(1),
        );
    chrome(
        pill_row(look)
            .key("account")
            .child(avatar(&account.name, own_photo(account, photos), look))
            .child(names)
            .children(trailing)
            .child(settings),
        look,
    )
}

/// The photo `account`'s own avatar shows, once read.
pub(crate) fn own_photo<'a>(
    account: &AccountEntry,
    photos: &'a AvatarPhotos,
) -> Option<&'a Pixels> {
    photos
        .user(account.id, account.id.user())
        .map(AvatarPhoto::pixels)
}

/// A pill's row: both pills are one height (`docs/design.md` §8).
pub(crate) fn pill_row(look: &Look) -> El {
    row()
        .w_full()
        .h(look.space(PANE_PILL_HEIGHT))
        .px(look.space(SPACE_LG))
        .gap(look.space(SPACE_MD))
        .center_y()
}

/// A floating pill's surface around `content`.
pub(crate) fn chrome(content: El, look: &Look) -> El {
    content.radius(look.radius(RADIUS_PILL)).pill_surface(look)
}

/// A picture, or the first letter of `name` on a neutral tile.
pub(crate) fn avatar(name: &str, image: Option<&Pixels>, look: &Look) -> El {
    let tile = el()
        .size(PILL_AVATAR_PT, PILL_AVATAR_PT)
        .radius(look.radius(RADIUS_CONTROL))
        .a11y_hidden();
    match image {
        Some(image) => tile.pixels(image),
        None => tile.center().fill(look.palette.surface_hover).child(
            text(initial(name))
                .font(look.font(TYPE_CAPTION_MEDIUM))
                .color(look.palette.text_secondary),
        ),
    }
}
