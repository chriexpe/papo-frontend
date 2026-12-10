//! Server settings' choice menus (`docs/design.md` §8, Rows: "a menu under the row"): Access,
//! New channel's Type and Category, a channel's Category, Limit to roles / Add a role, and the
//! server image's Change and Remove; each with its current value ticked, and what a pick does.
//!
//! Owns the menus and the picks; sending is `server_settings_send`'s.

use papo_sdk::Uuid;
use rune::Tx;

use super::{SettingChoice, Shell};
use crate::menu::{MenuAction, MenuItem};
use crate::settings::rows::server_channels::{category_move_to, category_name, kind_name};
use crate::settings::scope::{CategoryMove, NewChannelKind};
use crate::settings::{PageId, RowId, ServerTarget};
use crate::strings;

/// What a server settings choice menu sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ServerChoice {
    /// Access ⌄: Private opens Server password's form; Public asks in Make public's row.
    Access {
        public: bool,
    },
    NewChannelKind(NewChannelKind),
    NewChannelCategory(Option<Uuid>),
    /// A channel moved into a category, or out of every one.
    ChannelCategory {
        channel: Uuid,
        parent: Option<Uuid>,
    },
    /// A role listed on a channel, with the access an open channel gives (read, send, voice).
    AddRole {
        channel: Uuid,
        role: Uuid,
    },
    /// New webhook's channel.
    WebhookChannel(Uuid),
    /// The open webhook's image taken away.
    RemoveWebhookImage,
    /// The Audit log's Type, Channel, Date and Order menus.
    AuditType(Option<papo_sdk_ui::AuditFamily>),
    AuditChannel(Option<Uuid>),
    AuditDate(crate::settings::audit_filter::AuditPeriod),
    AuditOrder(bool),
}

impl Shell {
    /// A server settings choice row's menu, its current value ticked.
    pub(super) fn server_choice_items(&self, row: RowId) -> Option<Vec<MenuItem>> {
        let facts = self.server_facts()?;
        if let Some(items) = self
            .webhook_choice_items(row, &facts)
            .or_else(|| self.audit_choice_items(row, &facts))
        {
            return Some(items);
        }
        let item = |key: String, label: String, choice: ServerChoice, ticked: bool| {
            MenuItem::plain(
                &key,
                label,
                MenuAction::Setting(SettingChoice::Server(choice)),
                false,
            )
            .with_radio(ticked)
        };
        let categories = |current: Option<Uuid>, choose: &dyn Fn(Option<Uuid>) -> ServerChoice| {
            std::iter::once(None)
                .chain(
                    facts
                        .channels
                        .iter()
                        .filter(|channel| channel.is_category())
                        .map(|category| Some(category.id)),
                )
                .map(|parent| {
                    item(
                        format!("server-category-{parent:?}"),
                        category_name(&facts, parent),
                        choose(parent),
                        parent == current,
                    )
                })
                .collect::<Vec<_>>()
        };
        let items = match row {
            RowId::ServerAccess => [true, false]
                .into_iter()
                .map(|public| {
                    let label = if public {
                        strings::server_access_public()
                    } else {
                        strings::server_access_private()
                    };
                    item(
                        format!("server-access-{public}"),
                        label.to_owned(),
                        ServerChoice::Access { public },
                        facts.public == Some(public),
                    )
                })
                .collect(),
            RowId::NewChannelType => [NewChannelKind::Text, NewChannelKind::Voice]
                .into_iter()
                .map(|kind| {
                    let shown = match kind {
                        NewChannelKind::Text => papo_sdk::ChannelKind::Text,
                        NewChannelKind::Voice => papo_sdk::ChannelKind::Voice,
                    };
                    item(
                        format!("server-new-kind-{kind:?}"),
                        kind_name(shown).to_owned(),
                        ServerChoice::NewChannelKind(kind),
                        facts.new_channel.voice == (kind == NewChannelKind::Voice),
                    )
                })
                .collect(),
            RowId::NewChannelCategory => categories(facts.new_channel.parent, &|parent| {
                ServerChoice::NewChannelCategory(parent)
            }),
            RowId::ChannelCategory(channel) => {
                let current = facts.channel(channel)?.parent;
                categories(current, &|parent| ServerChoice::ChannelCategory {
                    channel,
                    parent,
                })
            }
            RowId::ChannelAddRole(channel) => {
                let listed = &facts.channel(channel)?.access;
                facts
                    .roles
                    .iter()
                    .filter(|role| !listed.iter().any(|(id, _)| *id == role.id))
                    .map(|role| {
                        item(
                            format!("server-add-role-{}", role.id),
                            role.name.clone(),
                            ServerChoice::AddRole {
                                channel,
                                role: role.id,
                            },
                            false,
                        )
                    })
                    .collect()
            }
            _ => return None,
        };
        Some(items)
    }

    /// A server settings choice was picked.
    pub(super) fn server_chosen(&mut self, choice: ServerChoice, tx: &mut Tx) {
        let Some(facts) = self.server_facts() else {
            return;
        };
        match choice {
            ServerChoice::WebhookChannel(_) | ServerChoice::RemoveWebhookImage => {
                self.webhook_chosen(choice);
            }
            ServerChoice::AuditType(_)
            | ServerChoice::AuditChannel(_)
            | ServerChoice::AuditDate(_)
            | ServerChoice::AuditOrder(_) => self.audit_chosen(choice),
            ServerChoice::Access { public } if facts.public == Some(public) => {}
            ServerChoice::Access { public: false } => {
                self.settings_page(PageId::ServerPassword, tx);
            }
            ServerChoice::Access { public: true } => {
                self.settings_ask(RowId::ServerMakePublic, tx);
            }
            ServerChoice::NewChannelKind(kind) => {
                if let Some(panel) = self.settings.as_mut() {
                    panel.new_channel.kind = kind;
                }
            }
            ServerChoice::NewChannelCategory(parent) => {
                if let Some(panel) = self.settings.as_mut() {
                    panel.new_channel.parent = parent;
                }
            }
            ServerChoice::ChannelCategory { channel, parent } => {
                if facts.channel(channel).is_none_or(|c| c.parent == parent) {
                    return;
                }
                let (Some(from), Some(to)) = (
                    facts.channel(channel).and_then(|c| c.position),
                    category_move_to(&facts, channel, parent),
                ) else {
                    return;
                };
                self.server_send(
                    RowId::ChannelCategory(channel),
                    ServerTarget::MoveChannel {
                        channel,
                        from,
                        to,
                        category: parent.map_or(CategoryMove::Out, CategoryMove::Into),
                    },
                );
            }
            ServerChoice::AddRole { channel, role } => {
                // An open channel gives everyone read, send and voice: a role listed first keeps
                // them, so limiting starts from what it had.
                let initial = papo_sdk_ui::new_channel_role_access();
                let access = crate::settings::scope::Access {
                    read: initial.read,
                    send: initial.send,
                    delete: initial.delete,
                    voice: initial.voice,
                };
                self.server_send(
                    RowId::ChannelAddRole(channel),
                    ServerTarget::ChannelAccess {
                        channel,
                        role,
                        access,
                    },
                );
            }
        }
    }
}

/// Whether the server's image is set: Remove shows then.
pub(super) fn has_image(shell: &Shell) -> bool {
    shell
        .server_settings_pictures()
        .is_some_and(|pictures| pictures.avatar.is_some())
}

/// The menu of the server image row: Change, and Remove while one is set.
pub(super) fn image_items(shell: &Shell) -> Vec<MenuItem> {
    use crate::image_editor::state::Use;
    let mut items = vec![MenuItem::plain(
        "settings-picture-change-ServerImage",
        strings::settings_image_change(),
        MenuAction::Setting(SettingChoice::ChangePicture(Use::ServerImage)),
        false,
    )];
    if has_image(shell) {
        items.push(MenuItem::plain(
            "settings-picture-remove-server",
            strings::settings_image_remove(),
            MenuAction::Setting(SettingChoice::RemoveServerImage),
            false,
        ));
    }
    items
}
