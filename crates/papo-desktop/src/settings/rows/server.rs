//! Server settings' pages (`docs/design.md` §8, Server settings), from what the account's
//! resources say of its server: Overview (name, image, access, password) here, Channels in
//! `server_channels`, Roles in `server_roles`, People and moderation in `server_people`. Which
//! pages show follows the account's capabilities.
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

/// The shortest query matched against the start of an id: shorter ones match people by chance.
const ID_QUERY_LEAST: usize = 8;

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
    /// Everyone the server lists, by name, banned people too, built once per snapshot; empty
    /// for the pages that list nobody.
    pub(crate) people: std::sync::Arc<[PersonFacts]>,
    /// The people search's text, folded; empty when nothing is searched.
    pub(crate) search: String,
    /// The server's custom emoji by name, with how each draws; filled only on Emoji.
    pub(crate) emoji: std::sync::Arc<[EmojiFacts]>,
    /// The account's emoji catalog has come (until then the page says it is loading).
    pub(crate) emoji_known: bool,
    /// How many custom emoji the server has.
    pub(crate) emoji_count: usize,
    /// Add emoji's name as typed (trimmed), and whether its picture is chosen.
    pub(crate) emoji_name: String,
    pub(crate) emoji_picked: bool,
    /// The Audit log as drawn, on its page.
    pub(crate) audit: std::sync::Arc<super::server_audit::AuditView>,
    /// The server's webhooks, read when a Webhooks page shows.
    pub(crate) webhooks: WebhookList,
    /// A webhook just made and its token, shown once on its page.
    pub(crate) made_webhook: Option<crate::settings::scope::MadeWebhook>,
    /// New webhook's choices so far: its name and channel.
    pub(crate) new_webhook: (String, Option<Uuid>),
    /// The server's address as saved, scheme included: a webhook posts to it.
    pub(crate) server_url: String,
    /// A role's colour being dragged on its disc, before it is saved.
    pub(crate) colour_draft: Option<(Uuid, crate::design::BackgroundColour)>,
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

impl PersonFacts {
    /// Whether `query` (folded) finds them: their name, their @username, or the start of
    /// their id.
    pub(crate) fn matches(&self, query: &str) -> bool {
        let handle = query.strip_prefix('@').unwrap_or(query);
        self.folded_name.contains(query)
            || (!handle.is_empty() && self.folded_username.contains(handle))
            || (query.len() >= ID_QUERY_LEAST && self.id.to_string().starts_with(query))
    }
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
    /// `#RRGGBB` as the backend holds it; none when the role has no colour.
    pub(crate) colour: Option<String>,
    /// Its permissions; none when the backend's record left one out, and then the role can't
    /// be changed from here (an update sends all eight).
    pub(crate) grants: Option<crate::settings::scope::RoleGrants>,
    /// How many people who aren't banned have it.
    pub(crate) count: usize,
}

/// The server's webhooks as last read.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum WebhookList {
    /// Not read yet, or being read.
    #[default]
    Loading,
    /// The read failed: Try again reads them again.
    Failed,
    Ready(std::sync::Arc<[WebhookFacts]>),
}

/// One webhook, not revoked.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WebhookFacts {
    pub(crate) id: Uuid,
    /// Its name, fixed once made.
    pub(crate) name: String,
    /// The name its messages show, when set.
    pub(crate) display_name: Option<String>,
    /// The channel it posts into.
    pub(crate) channel: Option<Uuid>,
}

impl WebhookFacts {
    /// The name its messages show: the display name, else its name.
    pub(crate) fn shown_name(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.name)
    }
}

/// One custom emoji.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EmojiFacts {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    /// Its image as content draws it: loading, ready, or failed.
    pub(crate) look: crate::emoji_images::EmojiLook,
}

/// One person on the server.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PersonFacts {
    pub(crate) id: Uuid,
    /// Their nickname, else their username.
    pub(crate) name: String,
    pub(crate) username: Option<String>,
    /// Their name and username folded (`search::fold`), for the search.
    pub(crate) folded_name: String,
    pub(crate) folded_username: String,
    pub(crate) roles: Vec<Uuid>,
    pub(crate) banned: bool,
    /// The server's owner, whom no one can ban.
    pub(crate) owner: bool,
    /// The account itself.
    pub(crate) me: bool,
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
            // The backend reads the audit log to those who manage the server.
            PageId::ServerOverview | PageId::ServerEmoji | PageId::ServerAudit => can.manage_server,
            PageId::ServerChannels => can.manage_channels,
            PageId::ServerRoles => can.manage_roles,
            PageId::ServerPeople => can.ban_nonowner,
            PageId::ServerWebhooks => can.manage_webhooks,
            _ => false,
        }
    }

    /// The pages in the nav that show, Overview (the subject tile) first.
    pub(crate) fn pages(&self) -> Vec<PageId> {
        [
            PageId::ServerOverview,
            PageId::ServerChannels,
            PageId::ServerRoles,
            PageId::ServerPeople,
            PageId::ServerEmoji,
            PageId::ServerWebhooks,
            PageId::ServerAudit,
        ]
        .into_iter()
        .filter(|page| self.allows(*page))
        .collect()
    }

    pub(crate) fn channel(&self, id: Uuid) -> Option<&ChannelFacts> {
        self.channels.iter().find(|channel| channel.id == id)
    }

    /// Webhook `id` as last read, or as its creation answered while the list lacks it.
    pub(crate) fn webhook(&self, id: Uuid) -> Option<&WebhookFacts> {
        let listed = match &self.webhooks {
            WebhookList::Ready(list) => list.iter().find(|webhook| webhook.id == id),
            WebhookList::Loading | WebhookList::Failed => None,
        };
        listed.or_else(|| {
            self.made_webhook
                .as_ref()
                .map(|made| &made.webhook)
                .filter(|webhook| webhook.id == id)
        })
    }

    /// A channel's name with its mark (`#general`), or "No channel".
    pub(crate) fn channel_label(&self, id: Option<Uuid>) -> String {
        id.and_then(|id| self.channel(id)).map_or_else(
            || strings::server_no_channel().to_owned(),
            |channel| format!("#{}", channel.name),
        )
    }

    pub(crate) fn role(&self, id: Uuid) -> Option<&RoleFacts> {
        self.roles.iter().find(|role| role.id == id)
    }

    /// The people the search finds, in the list's order; none while nothing is searched.
    pub(crate) fn found(&self) -> impl Iterator<Item = &PersonFacts> {
        let query = self.search.as_str();
        self.people
            .iter()
            .filter(move |person| !query.is_empty() && person.matches(query))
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
    match page.nav() {
        PageId::ServerOverview => match page {
            PageId::ServerPassword => password(facts),
            _ => overview(facts),
        },
        PageId::ServerRoles => super::server_roles::of(page, facts),
        PageId::ServerPeople => super::server_people::of(facts),
        PageId::ServerEmoji => super::server_emoji::of(facts),
        PageId::ServerWebhooks => super::server_webhooks::of(page, facts),
        PageId::ServerAudit => super::server_audit::of(facts),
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
