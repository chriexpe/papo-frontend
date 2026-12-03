//! Server settings' pages (`docs/design.md` §8, Server settings), from what the account's
//! resources say of its server: Overview (name, image, access, password) here, Channels in
//! `server_channels`. Which pages show follows the account's capabilities.
//!
//! Owns the pages' rows; the server's state is the SDK's, what a change does the shell's
//! (`shell/server_settings*.rs`).

use papo_sdk::Uuid;
use papo_sdk_ui::ServerCapabilities;

use super::{Context, Group, Kind, Row};
use crate::image_editor::state::Use;
use crate::settings::scope::Access;
use crate::settings::{PageId, RowId};
use crate::strings;

/// The longest server name the backend takes.
pub(crate) const SERVER_NAME_MOST: usize = 32;

/// What server settings show, as the account's resources last said.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ServerFacts {
    pub(crate) name: String,
    /// Public, private, or not known yet.
    pub(crate) public: Option<bool>,
    /// What the account may change; none until its permissions are known.
    pub(crate) capabilities: Option<ServerCapabilities>,
    /// Channels and categories in the backend's order.
    pub(crate) channels: Vec<ChannelFacts>,
    /// Roles in the backend's order.
    pub(crate) roles: Vec<RoleFacts>,
    /// The destructive row asking, if one is.
    pub(crate) asking: Option<RowId>,
    /// The row whose call is in flight.
    pub(crate) waiting: Option<RowId>,
    /// The channel list was read whole in this connection: a channel missing from it is gone.
    pub(crate) census_complete: bool,
    /// New channel's choices so far.
    pub(crate) new_channel: NewChannelFacts,
}

/// One channel or category.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ChannelFacts {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) kind: papo_sdk::ChannelKind,
    pub(crate) topic: Option<String>,
    pub(crate) parent: Option<Uuid>,
    /// The backend's server-wide position, 1-based.
    pub(crate) position: Option<i64>,
    /// The roles listed on it, in the backend's order, and what each may do; none listed means
    /// open to everyone.
    pub(crate) access: Vec<(Uuid, Access)>,
}

impl ChannelFacts {
    pub(crate) fn is_category(&self) -> bool {
        self.kind == papo_sdk::ChannelKind::Category
    }
}

/// One role.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RoleFacts {
    pub(crate) id: Uuid,
    pub(crate) name: String,
}

/// New channel's form as drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NewChannelFacts {
    pub(crate) name: String,
    pub(crate) voice: bool,
    pub(crate) parent: Option<Uuid>,
}

impl ServerFacts {
    /// Whether `page` may show for these capabilities.
    pub(crate) fn allows(&self, page: PageId) -> bool {
        let Some(can) = self.capabilities else {
            return false;
        };
        match page.nav() {
            PageId::ServerOverview => can.manage_server,
            PageId::ServerChannels => can.manage_channels,
            _ => false,
        }
    }

    /// The pages in the nav that show, Overview (the subject tile) first.
    pub(crate) fn pages(&self) -> Vec<PageId> {
        [PageId::ServerOverview, PageId::ServerChannels]
            .into_iter()
            .filter(|page| self.allows(*page))
            .collect()
    }

    pub(crate) fn channel(&self, id: Uuid) -> Option<&ChannelFacts> {
        self.channels.iter().find(|channel| channel.id == id)
    }

    pub(crate) fn role_name(&self, id: Uuid) -> String {
        self.roles.iter().find(|role| role.id == id).map_or_else(
            || strings::server_unnamed().to_owned(),
            |role| role.name.clone(),
        )
    }
}

/// Server settings' pages, while the account may see them.
pub(super) fn of(page: PageId, cx: &Context<'_>) -> Vec<Group> {
    let Some(facts) = cx.server else {
        return Vec::new();
    };
    if !facts.allows(page) {
        return Vec::new();
    }
    match page {
        PageId::ServerOverview => overview(facts),
        PageId::ServerPassword => password(facts),
        _ => super::server_channels::of(page, facts),
    }
}

/// The Overview nav tile's line.
pub(crate) fn overview_summary(facts: &ServerFacts) -> String {
    match facts.public {
        Some(true) => strings::server_access_public().to_owned(),
        Some(false) => strings::server_access_private().to_owned(),
        None => strings::server_overview_summary().to_owned(),
    }
}

fn overview(facts: &ServerFacts) -> Vec<Group> {
    let mut rows = vec![
        Row {
            id: RowId::ServerName,
            title: strings::server_name().to_owned(),
            sub: None,
            kind: Kind::Text {
                value: Some(facts.name.clone()),
                placeholder: String::new(),
                most: SERVER_NAME_MOST,
                editable: true,
            },
        },
        Row {
            id: RowId::ServerImage,
            title: strings::editor_server_image().to_owned(),
            sub: None,
            kind: Kind::Picture(Use::ServerImage),
        },
    ];
    if let Some(public) = facts.public {
        rows.push(Row {
            id: RowId::ServerAccess,
            title: strings::server_access().to_owned(),
            sub: Some(if public {
                strings::server_access_public_sub().to_owned()
            } else {
                strings::server_access_private_sub().to_owned()
            }),
            kind: Kind::Choice(overview_summary(facts)),
        });
        if !public {
            rows.push(Row {
                id: RowId::ServerPassword,
                title: strings::server_settings_password().to_owned(),
                sub: Some(strings::server_password_sub().to_owned()),
                kind: Kind::SubPage(PageId::ServerPassword, String::new()),
            });
        }
    }
    let mut groups = vec![Group { title: None, rows }];
    // Going public signs everyone out: it asks in its own row (§8: destructive rows last).
    if facts.public == Some(false) {
        groups.push(Group {
            title: None,
            rows: vec![Row {
                id: RowId::ServerMakePublic,
                title: strings::server_make_public().to_owned(),
                sub: Some(strings::server_signs_everyone_out().to_owned()),
                kind: Kind::Destructive {
                    question: strings::server_make_public_question(&facts.name),
                    confirm: strings::server_make_public().to_owned(),
                    asking: facts.asking == Some(RowId::ServerMakePublic),
                    busy: facts.waiting == Some(RowId::ServerMakePublic),
                },
            }],
        });
    }
    groups
}

/// Server password (and Make private): new and repeat, the rules' hint, and that saving signs
/// everyone out.
fn password(facts: &ServerFacts) -> Vec<Group> {
    vec![Group {
        title: None,
        rows: vec![Row {
            id: RowId::PasswordForm,
            title: strings::server_settings_password().to_owned(),
            sub: Some(strings::server_password_note(&facts.name)),
            kind: Kind::PasswordForm,
        }],
    }]
}
