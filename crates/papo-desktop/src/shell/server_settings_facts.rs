//! What server settings read from the account's resources (`docs/design.md` §8, Server
//! settings): the channels with their access, the roles with their colour, permissions and
//! count, and the people with their roles and bans. Pure: the snapshot in, the facts out.
//!
//! Owns the mapping; the watch and the panel are `server_settings`'.

use std::collections::HashMap;
use std::sync::Arc;

use papo_sdk::{AccountId, ResourceSnapshot, UserRecord, Uuid};

use crate::settings::role_colour::stored_colour;
use crate::settings::rows::server::{ChannelFacts, PersonFacts, RoleFacts};
use crate::settings::scope::{Access, grants_of};

pub(super) fn channels(resources: &ResourceSnapshot) -> Vec<ChannelFacts> {
    resources
        .channels
        .iter()
        .map(|channel| ChannelFacts {
            id: channel.id,
            name: channel.name.clone().unwrap_or_default(),
            kind: channel.kind,
            topic: channel.topic.clone(),
            parent: channel.parent_id,
            position: channel.position,
            access: channel
                .permissions
                .iter()
                .map(|overwrite| {
                    let role = match &overwrite.key {
                        papo_sdk::OverwriteKey::Canonical(id)
                        | papo_sdk::OverwriteKey::Noncanonical { id, .. } => *id,
                    };
                    let access = Access {
                        read: overwrite.read_channel,
                        send: overwrite.send_messages.unwrap_or(false),
                        delete: overwrite.delete_messages.unwrap_or(false),
                        voice: overwrite.connect_voice.unwrap_or(false),
                    };
                    (role, access)
                })
                .collect(),
        })
        .collect()
}

/// The roles in the backend's order, each with how many people who aren't banned have it.
pub(super) fn roles(resources: &ResourceSnapshot) -> Vec<RoleFacts> {
    let mut holders: HashMap<Uuid, usize> = HashMap::new();
    for user in roster(resources).filter(|user| user.banned != Some(true)) {
        for role in user.roles.iter().flatten() {
            *holders.entry(*role).or_default() += 1;
        }
    }
    resources
        .roles
        .iter()
        .map(|role| RoleFacts {
            id: role.id,
            name: role.name.clone().unwrap_or_default(),
            // Only `#RRGGBB` is a colour: anything else a server sends is none.
            colour: role.color.as_deref().and_then(stored_colour),
            grants: grants_of(&role.permissions),
            count: holders.get(&role.id).copied().unwrap_or_default(),
        })
        .collect()
}

/// Everyone the server lists, banned people too, by name (folded), then username.
pub(super) fn people(resources: &ResourceSnapshot, account: AccountId) -> Arc<[PersonFacts]> {
    let owner = resources
        .server
        .as_deref()
        .and_then(|server| server.owner_id);
    let mut people: Vec<PersonFacts> = roster(resources)
        .map(|user| {
            let name =
                papo_sdk_ui::display_name(user.nickname.as_deref(), user.username.as_deref())
                    .unwrap_or_default()
                    .to_owned();
            let fold = crate::settings::search::fold;
            PersonFacts {
                id: user.id,
                folded_name: fold(&name),
                folded_username: user.username.as_deref().map(fold).unwrap_or_default(),
                name,
                username: user.username.clone(),
                roles: user.roles.clone().unwrap_or_default(),
                banned: user.banned == Some(true),
                owner: owner == Some(user.id),
                me: user.id == account.user(),
            }
        })
        .collect();
    people.sort_by(|first, second| {
        first
            .folded_name
            .cmp(&second.folded_name)
            .then_with(|| first.username.cmp(&second.username))
            .then_with(|| first.id.cmp(&second.id))
    });
    people.into()
}

/// Everyone the roster lists, banned people too, with their records.
fn roster(resources: &ResourceSnapshot) -> impl Iterator<Item = &UserRecord> {
    resources
        .members
        .iter()
        .filter_map(|id| resources.users.get(id))
}
