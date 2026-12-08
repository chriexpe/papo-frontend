//! What the shown conversation is called (`docs/design.md` §10): a
//! channel's name, or a direct conversation's person (with presence) and
//! server; and the title pill at the header's left that shows it. The
//! composer's prompt says it too.
//!
//! Owns working the title out from the shell and drawing the pill; the
//! header around it is `pins_panel`'s.

use papo_sdk_ui::{PresenceMark, display_name};
use rune::{El, el, icon, row, text};

use super::Shell;
use crate::avatar_photos::AvatarPhoto;
use crate::design::{
    AVATAR_TITLE, HEADER_PILL_HEIGHT, Look, PILL_ICON_PT, PILL_OUTLINE_PT, RADIUS_PILL, SPACE_LG,
    SPACE_SM, SPACE_XS, Surfaces, TITLE_CALL_DIVIDER_PT, TITLE_CALL_DOT_PT, TYPE_BODY_STRONG,
    TYPE_CAPTION,
};
use crate::icons::{HASH, SPEAKER};
use crate::person_avatar::person_avatar;
use crate::strings;
use crate::tooltip::{Tip, TooltipHost};

/// The shown conversation's title.
pub(crate) enum Title<'a> {
    /// A server's channel, by name; a call channel says how many are in its call (§17).
    Channel {
        name: &'a str,
        /// `Some` for a call channel: how many are in its call.
        call: Option<usize>,
    },
    /// A direct conversation.
    Direct {
        name: String,
        server: String,
        presence: Option<PresenceMark>,
        /// The photo the person's avatar shows, once read.
        photo: Option<AvatarPhoto>,
    },
}

impl Title<'_> {
    /// The conversation's name: "#general", or the person in a DM.
    pub(crate) fn name(&self) -> String {
        match self {
            Title::Channel { name, call: None } => format!("#{name}"),
            Title::Channel { name, .. } => (*name).to_owned(),
            Title::Direct { name, .. } => name.clone(),
        }
    }

    /// The composer's prompt.
    pub(crate) fn placeholder(&self) -> String {
        match self {
            Title::Channel { name, call: None } => strings::composer_placeholder(name),
            Title::Channel { name, .. } => strings::composer_placeholder_call(name),
            Title::Direct { name, .. } => strings::composer_placeholder_direct(name),
        }
    }
}

impl Shell {
    /// The shown conversation's title; an empty channel name while none
    /// shows.
    pub(super) fn title(&self) -> Title<'_> {
        if let Some(picked) = self.nav.picked_dm() {
            let account = picked.id.account;
            return Title::Direct {
                name: display_name(picked.nickname.as_deref(), picked.username.as_deref())
                    .unwrap_or(strings::someone())
                    .to_owned(),
                server: self
                    .nav
                    .servers()
                    .get(account.server())
                    .map(|server| server.name.clone())
                    .unwrap_or_default(),
                presence: self
                    .people(account)
                    .and_then(|people| people.presence_mark(picked.user)),
                photo: self.avatar_photos().user(account, picked.user).cloned(),
            };
        }
        let entry = self
            .nav
            .selected()
            .zip(self.nav.selected_channel())
            .and_then(|(server, id)| server.channels.iter().find(|entry| entry.id == id));
        let Some(entry) = entry else {
            return Title::Channel {
                name: "",
                call: None,
            };
        };
        let call = entry.call.then(|| self.in_call_count(&entry.id));
        Title::Channel {
            name: entry.name.as_str(),
            call,
        }
    }
}

/// The title pill: # and the channel's name, or the person's avatar, name
/// and server.
/// The title pill's element key.
pub(crate) const TITLE_PILL_KEY: &str = "title-pill";
/// The element key of what the title pill says before any description: its own width, which
/// the call pill's room is reckoned from (the pill itself shrinks when the header is tight).
pub(crate) const TITLE_OWN_KEY: &str = "title-own";

/// The title's own parts, in a row that never shrinks.
fn own(look: &Look) -> El {
    row()
        .key(TITLE_OWN_KEY)
        .gap(look.space(SPACE_SM))
        .center_y()
}

/// The title pill; `strip` is a channel's description beside its name
/// while it shows, and `described` whether the channel has one (a press
/// then opens it, `Shell::open_description`).
pub(super) fn pill(title: &Title<'_>, strip: Option<El>, described: bool, look: &Look) -> El {
    let mut pill = row()
        .key(TITLE_PILL_KEY)
        // Its description shrinks to what the header leaves it.
        .shrink()
        .h(look.space(HEADER_PILL_HEIGHT))
        .px(look.space(SPACE_LG))
        .gap(look.space(SPACE_SM))
        .center_y()
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .role("heading");
    // Hover shows the description's strip again, and, where a press opens the description,
    // its tooltip.
    let tip =
        described.then(|| Tip::said(TITLE_PILL_KEY, strings::channel_description_open(), &[]));
    pill = pill.on_hover_change(move |shell: &mut Shell, on, tx| {
        shell.title_hovered(on);
        if let Some(tip) = &tip {
            shell.tooltip_hovered(tip.clone(), on, tx);
        }
    });
    if described {
        pill = pill
            .role("button")
            .description(strings::channel_description_open())
            // A wheel over it ends its tooltip, as over any control with one.
            .on_wheel(|shell: &mut Shell, _wheel, tx| {
                shell.tooltip_dismissed(tx);
                false
            })
            .focusable(true)
            .on_press_tx(|shell: &mut Shell, tx| shell.open_description(tx));
    }
    match title {
        Title::Channel { name, call } => {
            let mark = if call.is_some() { &SPEAKER } else { &HASH };
            let label = match call {
                Some(people @ 1..) => strings::call_channel_label(name, *people),
                _ => (*name).to_owned(),
            };
            pill.label(label)
                .child(
                    own(look)
                        .child(icon(mark, PILL_ICON_PT).color(look.palette.text_secondary))
                        .child(
                            text((*name).to_owned())
                                .font(look.font(TYPE_BODY_STRONG))
                                .color(look.palette.text_primary)
                                .a11y_hidden(),
                        )
                        .children(
                            call.filter(|people| *people > 0)
                                .map(|people| in_call(people, look)),
                        ),
                )
                .children(strip)
        }
        Title::Direct {
            name,
            server,
            presence,
            photo,
        } => {
            let spoken = match presence {
                Some(mark) => strings::person_with_presence(name, *mark),
                None => name.clone(),
            };
            pill.label(strings::direct_title_label(&spoken, server))
                .child(
                    own(look)
                        .child(person_avatar(
                            name,
                            photo.as_ref(),
                            AVATAR_TITLE,
                            *presence,
                            look.palette.surface_pill,
                            look,
                        ))
                        .child(
                            text(name.as_str())
                                .font(look.font(TYPE_BODY_STRONG))
                                .color(look.palette.text_primary)
                                .a11y_hidden(),
                        )
                        .child(
                            text(server.as_str())
                                .font(look.font(TYPE_CAPTION))
                                .color(look.palette.text_muted)
                                .a11y_hidden(),
                        ),
                )
        }
    }
}

/// "• {n} in the call" after a call channel's name: a hairline, the green dot, the count.
fn in_call(people: usize, look: &Look) -> El {
    row()
        .gap(look.space(SPACE_SM))
        .center_y()
        .a11y_hidden()
        .child(
            el().w(PILL_OUTLINE_PT)
                .h(TITLE_CALL_DIVIDER_PT)
                .mx(look.space(SPACE_XS))
                .fill(look.palette.line_subtle),
        )
        .child(
            el().size(TITLE_CALL_DOT_PT, TITLE_CALL_DOT_PT)
                .radius(TITLE_CALL_DOT_PT / 2.0)
                .fill(look.palette.call_speaking),
        )
        .child(
            text(strings::call_count(people))
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_secondary)
                .max_lines(1),
        )
}
