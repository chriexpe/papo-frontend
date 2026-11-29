//! What the shown conversation is called (`docs/design.md` §10): a
//! channel's name, or a direct conversation's person (with presence) and
//! server; and the title pill at the header's left that shows it. The
//! composer's prompt says it too.
//!
//! Owns working the title out from the shell and drawing the pill; the
//! header around it is `pins_panel`'s.

use papo_sdk_ui::{PresenceMark, display_name};
use rune::{El, icon, row, text};

use super::Shell;
use crate::avatar_photos::AvatarPhoto;
use crate::design::{
    AVATAR_TITLE, HEADER_PILL_HEIGHT, Look, PILL_ICON_PT, RADIUS_PILL, SPACE_LG, SPACE_SM,
    Surfaces, TYPE_BODY_STRONG, TYPE_CAPTION,
};
use crate::icons::HASH;
use crate::person_avatar::person_avatar;
use crate::strings;

/// The shown conversation's title.
pub(crate) enum Title<'a> {
    /// A server's channel, by name.
    Channel(&'a str),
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
            Title::Channel(channel) => format!("#{channel}"),
            Title::Direct { name, .. } => name.clone(),
        }
    }

    /// The composer's prompt.
    pub(crate) fn placeholder(&self) -> String {
        match self {
            Title::Channel(channel) => strings::composer_placeholder(channel),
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
                photo: self
                    .avatar_photos()
                    .get(account, Some(picked.user))
                    .cloned(),
            };
        }
        let channel = self
            .nav
            .selected()
            .zip(self.nav.selected_channel())
            .and_then(|(server, id)| server.text_channels.iter().find(|entry| entry.id == id))
            .map_or("", |entry| entry.name.as_str());
        Title::Channel(channel)
    }
}

/// The title pill: # and the channel's name, or the person's avatar, name
/// and server.
/// The title pill's element key.
pub(crate) const TITLE_PILL_KEY: &str = "title-pill";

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
        .role("heading")
        // Hover shows the description's strip again.
        .on_hover_change(|shell: &mut Shell, on, _tx| shell.title_hovered(on));
    if described {
        pill = pill
            .role("button")
            .help(strings::channel_description_open())
            .focusable(true)
            .on_press_tx(|shell: &mut Shell, tx| shell.open_description(tx));
    }
    match title {
        Title::Channel(channel) => pill
            .label((*channel).to_owned())
            .child(icon(&HASH, PILL_ICON_PT).color(look.palette.text_secondary))
            .child(
                text((*channel).to_owned())
                    .font(look.font(TYPE_BODY_STRONG))
                    .color(look.palette.text_primary),
            )
            .children(strip),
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
                )
        }
    }
}
