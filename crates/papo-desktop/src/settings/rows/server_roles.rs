//! Server settings › Roles (`docs/design.md` §8): Create role, every role in the backend's
//! order with its colour and count, and a role's page: Name, Colour (swatches, and a custom
//! colour on the disc), People with this role ›, the eight permissions, Delete role last.
//! People with this role lists them, each with Remove, and gives the role to whoever the
//! search finds.
//!
//! Roles show as the backend lists them, oldest first: their order, hierarchy and "Show
//! members separately" wait for the backend's permission overhaul (B-037).
//!
//! Owns the rows; changes are the shell's (`shell/server_settings_roles.rs`).

use super::people_list::{listed, people_search, person_row, plain_button};
use super::server::{PersonFacts, RoleFacts, ServerFacts};
use super::{Group, Kind, Row};
use crate::design::BackgroundColour;
use crate::settings::role_colour::{colour_name, disc_point};
use crate::settings::scope::{PeopleList, RolePerm};
use crate::settings::{PageId, RowId};
use crate::strings;

/// The longest role name the backend takes.
pub(crate) use papo_sdk_ui::ROLE_NAME_MAX_CHARS as ROLE_NAME_MOST;

/// The longest colour code: `#RRGGBB`.
pub(crate) use papo_sdk_ui::ROLE_COLOUR_MAX_CHARS as COLOUR_CODE_MOST;

/// Where a role with no colour starts on the disc.
const DISC_START: BackgroundColour = BackgroundColour {
    hue_degrees: 256.0,
    vividness: 0.6,
};

pub(super) fn of(page: PageId, facts: &ServerFacts) -> Vec<Group> {
    match page {
        PageId::ServerRoles => list(facts),
        PageId::ServerRole(id) => facts.role(id).map(|r| role(r, facts)).unwrap_or_default(),
        PageId::ServerRolePeople(id) => {
            facts.role(id).map(|r| people(r, facts)).unwrap_or_default()
        }
        PageId::ServerRoleColour(id) => {
            facts.role(id).map(|r| colour(r, facts)).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

fn list(facts: &ServerFacts) -> Vec<Group> {
    let create = Group {
        title: None,
        rows: vec![Row {
            id: RowId::CreateRole,
            title: strings::server_create_role().to_owned(),
            sub: None,
            kind: Kind::Text {
                value: None,
                placeholder: strings::server_role_name_placeholder().to_owned(),
                most: ROLE_NAME_MOST,
                editable: true,
            },
        }],
    };
    let roles: Vec<Row> = facts
        .roles
        .iter()
        .map(|role| Row {
            id: RowId::ServerRoleItem(role.id),
            title: role.name.clone(),
            sub: None,
            kind: Kind::RoleItem {
                page: PageId::ServerRole(role.id),
                colour: role.colour.clone(),
                count: strings::server_people_count(role.count),
            },
        })
        .collect();
    if roles.is_empty() {
        return vec![create];
    }
    vec![
        create,
        Group {
            title: None,
            rows: roles,
        },
    ]
}

fn role(role: &RoleFacts, facts: &ServerFacts) -> Vec<Group> {
    let id = role.id;
    let about = Group {
        title: None,
        rows: vec![
            Row {
                id: RowId::RoleName(id),
                title: strings::server_role_name().to_owned(),
                sub: None,
                kind: Kind::Text {
                    value: Some(role.name.clone()),
                    placeholder: String::new(),
                    most: ROLE_NAME_MOST,
                    editable: role.grants.is_some(),
                },
            },
            Row {
                id: RowId::RoleColour(id),
                title: strings::server_role_colour().to_owned(),
                sub: Some(colour_name(role.colour.as_deref())),
                kind: Kind::RoleColour {
                    role: id,
                    colour: role.colour.clone(),
                    usable: role.grants.is_some() && facts.waiting.is_none(),
                },
            },
            Row {
                id: RowId::RolePeople(id),
                title: strings::server_role_people().to_owned(),
                sub: None,
                kind: Kind::SubPage(
                    PageId::ServerRolePeople(id),
                    strings::server_people_count(role.count),
                ),
            },
        ],
    };
    let permissions = match role.grants {
        Some(grants) => Group {
            title: Some(strings::server_permissions().to_owned()),
            rows: RolePerm::ALL
                .into_iter()
                .map(|perm| Row {
                    id: RowId::RolePermission(id, perm),
                    title: perm_name(perm).to_owned(),
                    sub: Some(perm_sub(perm).to_owned()),
                    kind: Kind::Switch(perm.get(grants)),
                })
                .collect(),
        },
        // An update replaces every permission: without all eight it can't be sent.
        None => Group {
            title: Some(strings::server_permissions().to_owned()),
            rows: vec![Row {
                id: RowId::RoleLocked(id),
                title: strings::server_permissions_unknown().to_owned(),
                sub: None,
                kind: Kind::Info,
            }],
        },
    };
    let delete = Group {
        title: None,
        rows: vec![Row {
            id: RowId::DeleteRole(id),
            title: strings::server_delete_role().to_owned(),
            sub: Some(strings::server_delete_role_sub(role.count)),
            kind: Kind::Destructive {
                question: strings::server_delete_role_question(&role.name),
                confirm: strings::server_delete().to_owned(),
                asking: facts.asking == Some(RowId::DeleteRole(id)),
                busy: facts.waiting == Some(RowId::DeleteRole(id)),
            },
        }],
    };
    vec![about, permissions, delete]
}

/// A role's custom colour: the disc, then the colour as digits.
fn colour(role: &RoleFacts, facts: &ServerFacts) -> Vec<Group> {
    let id = role.id;
    let point = facts
        .colour_draft
        .filter(|(draft, _)| *draft == id)
        .map(|(_, point)| point)
        .or_else(|| role.colour.as_deref().and_then(disc_point))
        .unwrap_or(DISC_START);
    // Without all eight permissions the role can't be sent, so nothing here can change.
    if role.grants.is_none() {
        return vec![Group {
            title: None,
            rows: vec![Row {
                id: RowId::RoleLocked(id),
                title: strings::server_permissions_unknown().to_owned(),
                sub: None,
                kind: Kind::Info,
            }],
        }];
    }
    vec![Group {
        title: None,
        rows: vec![
            Row {
                id: RowId::RoleColourDisc(id),
                title: strings::server_role_colour().to_owned(),
                sub: None,
                kind: Kind::RoleColourDisc {
                    role: id,
                    colour: point,
                },
            },
            Row {
                id: RowId::RoleColourHex(id),
                title: strings::server_colour_digits().to_owned(),
                sub: Some(strings::server_colour_digits_sub().to_owned()),
                kind: Kind::Text {
                    value: role.colour.clone(),
                    placeholder: "#RRGGBB".to_owned(),
                    most: COLOUR_CODE_MOST,
                    editable: role.grants.is_some(),
                },
            },
        ],
    }]
}

/// People with this role: the search (to give it to someone), what it finds among those
/// without it, then those who have it (narrowed by the search too).
fn people(role: &RoleFacts, facts: &ServerFacts) -> Vec<Group> {
    let id = role.id;
    let usable = facts.waiting.is_none();
    let mut groups = vec![people_search()];
    if !facts.search.is_empty() {
        let found: Vec<&PersonFacts> = facts
            .found()
            .filter(|person| !person.banned && !person.roles.contains(&id))
            .collect();
        groups.push(Group {
            title: Some(strings::server_give_role(&role.name)),
            rows: listed(PeopleList::Give, &found, |person| {
                person_row(
                    person,
                    RowId::RoleAdd(id, person.id),
                    plain_button(
                        strings::server_add(),
                        strings::server_give_role_spoken(&role.name, &person.name),
                        usable,
                    ),
                )
            }),
        });
    }
    let holders: Vec<&PersonFacts> = facts
        .people
        .iter()
        .filter(|person| !person.banned && person.roles.contains(&id))
        .filter(|person| facts.search.is_empty() || person.matches(&facts.search))
        .collect();
    groups.push(Group {
        title: Some(strings::server_role_holders(role.count)),
        rows: listed(PeopleList::Holders, &holders, |person| {
            person_row(
                person,
                RowId::RoleRemove(id, person.id),
                plain_button(
                    strings::server_remove(),
                    strings::server_take_role_spoken(&role.name, &person.name),
                    usable,
                ),
            )
        }),
    });
    groups
}

pub(crate) fn perm_name(perm: RolePerm) -> &'static str {
    match perm {
        RolePerm::ManageServer => strings::server_perm_manage_server(),
        RolePerm::ManageChannels => strings::server_perm_manage_channels(),
        RolePerm::ManageRoles => strings::server_perm_manage_roles(),
        RolePerm::ManageWebhooks => strings::server_perm_manage_webhooks(),
        RolePerm::BanMembers => strings::server_perm_ban_members(),
        RolePerm::PinMessage => strings::server_perm_pin_message(),
        RolePerm::EveryoneMessage => strings::server_perm_everyone_message(),
        RolePerm::SendAttachment => strings::server_perm_send_attachment(),
    }
}

/// What a permission lets the role do, as the backend checks it.
fn perm_sub(perm: RolePerm) -> &'static str {
    match perm {
        RolePerm::ManageServer => strings::server_perm_manage_server_sub(),
        RolePerm::ManageChannels => strings::server_perm_manage_channels_sub(),
        RolePerm::ManageRoles => strings::server_perm_manage_roles_sub(),
        RolePerm::ManageWebhooks => strings::server_perm_manage_webhooks_sub(),
        RolePerm::BanMembers => strings::server_perm_ban_members_sub(),
        RolePerm::PinMessage => strings::server_perm_pin_message_sub(),
        RolePerm::EveryoneMessage => strings::server_perm_everyone_message_sub(),
        RolePerm::SendAttachment => strings::server_perm_send_attachment_sub(),
    }
}
