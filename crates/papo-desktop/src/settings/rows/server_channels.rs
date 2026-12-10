//! Server settings › Channels (`docs/design.md` §8): Create channel and Create category, every
//! channel and category in the channel list's order with ↑ ↓ (among its siblings) and ›; New
//! channel's form; and a channel's page: Name, Topic (text channels), Type (fixed once made),
//! Category ⌄, Access, and Delete last.
//!
//! Access follows the backend (Christian, 2026-12-03): with no role listed a channel is open
//! (everyone reads, sends and joins; deleting others' messages needs a role), which the page
//! says, with "Limit to roles…". Each listed role has its switches; once any role is listed, only
//! listed roles get what their switches give, and removing the last role opens it again.
//!
//! Owns the rows and the pure order rules (siblings, where a category move lands); changes are
//! the shell's (`shell/server_settings_rows.rs`, `server_settings_choices.rs`).

use papo_sdk::{ChannelKind, Uuid};

use super::server::{ChannelFacts, ServerFacts};
use super::{Group, Kind, Row};
use crate::settings::scope::AccessBit;
use crate::settings::{PageId, RowId};
use crate::strings;

/// The longest channel name and topic the backend takes.
pub(crate) use papo_sdk_ui::CHANNEL_NAME_MAX_CHARS as CHANNEL_NAME_MOST;
pub(crate) use papo_sdk_ui::CHANNEL_TOPIC_MAX_CHARS as CHANNEL_TOPIC_MOST;

pub(super) fn of(page: PageId, facts: &ServerFacts) -> Vec<Group> {
    match page {
        PageId::ServerChannels => list(facts),
        PageId::ServerNewChannel => new_channel(facts),
        PageId::ServerChannel(id) => facts
            .channel(id)
            .map(|c| channel(c, facts))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The channel list in its drawn order: each category followed by its channels, after the
/// channels in none.
pub(crate) fn drawn_order(facts: &ServerFacts) -> Vec<&ChannelFacts> {
    // A channel whose category isn't listed shows with the loose ones, never nowhere.
    let listed = |parent: Option<Uuid>| {
        parent.is_some_and(|id| facts.channel(id).is_some_and(ChannelFacts::is_category))
    };
    let loose = facts
        .channels
        .iter()
        .filter(|c| !c.is_category() && !listed(c.parent));
    let mut order: Vec<&ChannelFacts> = loose.collect();
    for category in facts.channels.iter().filter(|c| c.is_category()) {
        order.push(category);
        order.extend(
            facts
                .channels
                .iter()
                .filter(|c| c.parent == Some(category.id)),
        );
    }
    order
}

/// The channel `id`'s siblings (its category's channels, the loose channels, or the
/// categories), in order.
pub(crate) fn siblings(facts: &ServerFacts, id: Uuid) -> Vec<&ChannelFacts> {
    let Some(this) = facts.channel(id) else {
        return Vec::new();
    };
    let group = papo_sdk_ui::channel_move_group(this.is_category(), this.parent);
    facts
        .channels
        .iter()
        .filter(|c| papo_sdk_ui::channel_move_group(c.is_category(), c.parent) == group)
        .collect()
}

/// Where channel `id` lands (its server-wide position) when it moves into category `parent`
/// (none: out of every category): after the category's last channel, or right under the
/// category when it has none; out of a category, after the last loose channel, or first.
pub(crate) fn category_move_to(facts: &ServerFacts, id: Uuid, parent: Option<Uuid>) -> Option<i64> {
    let from = facts.channel(id)?.position?;
    let last = facts
        .channels
        .iter()
        .filter(|c| !c.is_category() && c.parent == parent && c.id != id)
        .filter_map(|c| c.position)
        .max();
    let after = match (last, parent) {
        (Some(last), _) => last,
        (None, Some(category)) => facts.channel(category)?.position?,
        (None, None) => 0,
    };
    // Positions after `from` move up by one once it leaves its place.
    Some(if after < from {
        after + 1
    } else {
        after.max(1)
    })
}

fn list(facts: &ServerFacts) -> Vec<Group> {
    let create = Group {
        title: None,
        rows: vec![
            Row {
                id: RowId::CreateChannel,
                title: strings::server_create_channel().to_owned(),
                sub: None,
                kind: Kind::SubPage(PageId::ServerNewChannel, String::new()),
            },
            Row {
                id: RowId::CreateCategory,
                title: strings::server_create_category().to_owned(),
                sub: None,
                kind: Kind::Text {
                    value: None,
                    placeholder: strings::server_category_name().to_owned(),
                    most: CHANNEL_NAME_MOST,
                    editable: true,
                },
            },
        ],
    };
    let rows: Vec<Row> = drawn_order(facts)
        .into_iter()
        .map(|channel| {
            let siblings = siblings(facts, channel.id);
            let at = siblings.iter().position(|c| c.id == channel.id);
            let indented = channel.parent.is_some();
            Row {
                id: RowId::ServerChannel(channel.id),
                title: shown_name(channel, indented),
                sub: None,
                kind: Kind::Ordered {
                    page: PageId::ServerChannel(channel.id),
                    value: kind_name(channel.kind).to_owned(),
                    up: at.is_some_and(|at| at > 0),
                    down: at.is_some_and(|at| at + 1 < siblings.len()),
                },
            }
        })
        .collect();
    if rows.is_empty() {
        return vec![create];
    }
    vec![create, Group { title: None, rows }]
}

/// A channel's name as listed: `#` for text, the category's name as it is, a category's
/// channels shown under it.
fn shown_name(channel: &ChannelFacts, indented: bool) -> String {
    let name = match channel.kind {
        ChannelKind::Text => format!("# {}", channel.name),
        _ => channel.name.clone(),
    };
    if indented {
        format!("    {name}")
    } else {
        name
    }
}

pub(crate) fn kind_name(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Voice => strings::server_type_voice(),
        ChannelKind::Category => strings::server_type_category(),
        ChannelKind::Text => strings::server_type_text(),
    }
}

/// The name of category `parent`, or None's.
pub(crate) fn category_name(facts: &ServerFacts, parent: Option<Uuid>) -> String {
    parent.and_then(|id| facts.channel(id)).map_or_else(
        || strings::server_no_category().to_owned(),
        |c| c.name.clone(),
    )
}

fn new_channel(facts: &ServerFacts) -> Vec<Group> {
    let form = &facts.new_channel;
    let kind = if form.voice {
        ChannelKind::Voice
    } else {
        ChannelKind::Text
    };
    vec![
        Group {
            title: None,
            rows: vec![
                Row {
                    id: RowId::NewChannelName,
                    title: strings::server_channel_name().to_owned(),
                    sub: None,
                    kind: Kind::Text {
                        value: (!form.name.is_empty()).then(|| form.name.clone()),
                        placeholder: strings::server_new_channel_placeholder().to_owned(),
                        most: CHANNEL_NAME_MOST,
                        editable: true,
                    },
                },
                Row {
                    id: RowId::NewChannelType,
                    title: strings::server_channel_type().to_owned(),
                    sub: None,
                    kind: Kind::Choice(kind_name(kind).to_owned()),
                },
                Row {
                    id: RowId::NewChannelCategory,
                    title: strings::server_channel_category().to_owned(),
                    sub: None,
                    kind: Kind::Choice(category_name(facts, form.parent)),
                },
            ],
        },
        Group {
            title: None,
            rows: vec![Row {
                id: RowId::NewChannelCreate,
                title: strings::server_create().to_owned(),
                sub: form
                    .name
                    .is_empty()
                    .then(|| strings::server_new_channel_needs_name().to_owned()),
                kind: Kind::Action,
            }],
        },
    ]
}

fn channel(channel: &ChannelFacts, facts: &ServerFacts) -> Vec<Group> {
    let id = channel.id;
    let mut about = vec![Row {
        id: RowId::ChannelName(id),
        title: strings::server_channel_name().to_owned(),
        sub: None,
        kind: Kind::Text {
            value: Some(channel.name.clone()),
            placeholder: String::new(),
            most: CHANNEL_NAME_MOST,
            editable: true,
        },
    }];
    if channel.kind == ChannelKind::Text {
        about.push(Row {
            id: RowId::ChannelTopic(id),
            title: strings::server_channel_topic().to_owned(),
            sub: None,
            kind: Kind::Text {
                value: channel.topic.clone(),
                placeholder: strings::server_channel_no_topic().to_owned(),
                most: CHANNEL_TOPIC_MOST,
                editable: true,
            },
        });
    }
    about.push(Row {
        id: RowId::ChannelType(id),
        title: strings::server_channel_type().to_owned(),
        sub: None,
        kind: Kind::Value(kind_name(channel.kind).to_owned()),
    });
    if !channel.is_category() {
        about.push(Row {
            id: RowId::ChannelCategory(id),
            title: strings::server_channel_category().to_owned(),
            sub: None,
            kind: Kind::Choice(category_name(facts, channel.parent)),
        });
    }
    let mut groups = vec![Group {
        title: None,
        rows: about,
    }];
    if !channel.is_category() {
        groups.extend(access(channel, facts));
    }
    let (question, sub) = if channel.is_category() {
        (
            strings::server_delete_category_question(&channel.name),
            strings::server_delete_category_sub(),
        )
    } else {
        (
            strings::server_delete_channel_question(&channel.name),
            strings::server_delete_channel_sub(),
        )
    };
    groups.push(Group {
        title: None,
        rows: vec![Row {
            id: RowId::DeleteChannel(id),
            title: if channel.is_category() {
                strings::server_delete_category().to_owned()
            } else {
                strings::server_delete_channel().to_owned()
            },
            sub: Some(sub.to_owned()),
            kind: Kind::Destructive {
                question,
                confirm: strings::server_delete().to_owned(),
                asking: facts.asking == Some(RowId::DeleteChannel(id)),
                busy: facts.waiting == Some(RowId::DeleteChannel(id)),
            },
        }],
    });
    groups
}

/// Access: open, with "Limit to roles…"; or one group per listed role with its switches and
/// its removal, then "Add a role…".
fn access(channel: &ChannelFacts, facts: &ServerFacts) -> Vec<Group> {
    let id = channel.id;
    let bits: &[AccessBit] = if channel.kind == ChannelKind::Voice {
        &[
            AccessBit::Read,
            AccessBit::Send,
            AccessBit::Delete,
            AccessBit::Voice,
        ]
    } else {
        &[AccessBit::Read, AccessBit::Send, AccessBit::Delete]
    };
    let unlisted = facts
        .roles
        .iter()
        .any(|role| !channel.access.iter().any(|(listed, _)| *listed == role.id));
    if channel.access.is_empty() {
        let mut rows = vec![Row {
            id: RowId::ChannelOpen(id),
            title: strings::server_access_open().to_owned(),
            sub: Some(strings::server_access_open_sub().to_owned()),
            kind: Kind::Info,
        }];
        if unlisted {
            rows.push(Row {
                id: RowId::ChannelAddRole(id),
                title: strings::server_limit_to_roles().to_owned(),
                sub: Some(strings::server_limit_to_roles_sub().to_owned()),
                kind: Kind::Choice(String::new()),
            });
        }
        return vec![Group {
            title: Some(strings::server_access_title().to_owned()),
            rows,
        }];
    }
    let mut groups: Vec<Group> = channel
        .access
        .iter()
        .enumerate()
        .map(|(index, (role, granted))| {
            let mut rows: Vec<Row> = bits
                .iter()
                .map(|bit| Row {
                    id: RowId::ChannelAccess(id, *role, *bit),
                    title: access_name(*bit).to_owned(),
                    sub: None,
                    kind: Kind::Switch(granted.get(*bit)),
                })
                .collect();
            rows.push(Row {
                id: RowId::ChannelRemoveRole(id, *role),
                title: strings::server_remove_role().to_owned(),
                sub: (channel.access.len() == 1)
                    .then(|| strings::server_remove_last_role_sub().to_owned()),
                kind: Kind::Action,
            });
            let name = facts.role_name(*role);
            Group {
                title: Some(if index == 0 {
                    strings::server_access_role_first(&name)
                } else {
                    name
                }),
                rows,
            }
        })
        .collect();
    if unlisted {
        groups.push(Group {
            title: None,
            rows: vec![Row {
                id: RowId::ChannelAddRole(id),
                title: strings::server_add_role().to_owned(),
                sub: None,
                kind: Kind::Choice(String::new()),
            }],
        });
    }
    groups
}

pub(crate) fn access_name(bit: AccessBit) -> &'static str {
    match bit {
        AccessBit::Read => strings::server_access_read(),
        AccessBit::Send => strings::server_access_send(),
        AccessBit::Delete => strings::server_access_delete(),
        AccessBit::Voice => strings::server_access_voice(),
    }
}

#[cfg(test)]
mod tests;
