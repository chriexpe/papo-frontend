//! Server settings › Roles and People and moderation, headless: the roles with their counts,
//! a role's page, the members and the banned, Ban asking first, and the people search.

use std::sync::Arc;

use papo_sdk::{Channel, Generation, ResourceSnapshot, Role, RoleSummary, UserSummary};

use super::navigation::click;
use super::replying::conversation;
use super::settings;
use super::*;
use crate::channel_pane::SERVER_OPTIONS_KEY;
use crate::settings::scope::{PeopleList, RolePerm};
use crate::settings::{PageId, RowId};
use crate::timeline::TimelineKey;
use rune::{Key, KeyEvent, Mods};

fn shown(rt: &Runtime<Shell>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

fn moderator() -> Uuid {
    Uuid::from_u128(0x4200)
}

fn lia() -> Uuid {
    Uuid::from_u128(0x4201)
}

fn bia() -> Uuid {
    Uuid::from_u128(0x4202)
}

fn spam() -> Uuid {
    Uuid::from_u128(0x4203)
}

/// A role whose record leaves its permissions out.
fn old_role() -> Uuid {
    Uuid::from_u128(0x4210)
}

/// The account owns Lumen; Lia moderates; Spam, banned, still holds the role; Bia has none.
fn lumen(key: TimelineKey) -> ResourceSnapshot {
    let server = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(0x4000).to_string(),
        "name": "Lumen",
        "owner_id": key.account.user().to_string(),
    }))
    .unwrap();
    let channel = Channel {
        id: Some(key.channel.to_string()),
        name: Some("general".to_owned()),
        r#type: Some("text".to_owned()),
        position: Some(1),
        permissions: Some(Vec::new()),
        ..Channel::default()
    };
    let mut role = Role {
        id: Some(moderator().to_string()),
        name: Some("Mod".to_owned()),
        color: Some("#0090FF".to_owned()),
        ..Role::default()
    };
    let grants = role.permissions.get_or_insert_default();
    for flag in [
        &mut grants.manage_server,
        &mut grants.manage_channels,
        &mut grants.manage_roles,
        &mut grants.manage_webhooks,
        &mut grants.ban_members,
        &mut grants.pin_message,
        &mut grants.everyone_message,
        &mut grants.send_attachment,
    ] {
        *flag = Some(false);
    }
    grants.pin_message = Some(true);
    let holds_mod = || {
        Some(vec![RoleSummary {
            id: Some(moderator().to_string()),
            name: Some("Mod".to_owned()),
            color: Some("#0090FF".to_owned()),
        }])
    };
    let person = |id: Uuid, name: &str| UserSummary {
        id: Some(id.to_string()),
        username: Some(name.to_owned()),
        banned: Some(false),
        roles: Some(Vec::new()),
        ..UserSummary::default()
    };
    let mut lia_user = person(lia(), "lia");
    lia_user.roles = holds_mod();
    let mut spam_user = person(spam(), "spam");
    spam_user.roles = holds_mod();
    spam_user.banned = Some(true);
    ResourceSnapshot::fixture(
        Generation::for_test(1),
        Some(server),
        vec![channel],
        vec![
            role,
            Role {
                id: Some(old_role().to_string()),
                name: Some("Old".to_owned()),
                // The permissions are there, each left out.
                permissions: Some(papo_sdk::operations::roles::RolePermissions::default()),
                ..Role::default()
            },
        ],
        vec![
            person(key.account.user(), "me"),
            lia_user,
            person(bia(), "bia"),
            spam_user,
        ],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        key.account.user(),
    )
    .unwrap()
}

/// Server settings open on `page` for the account's own Lumen.
pub(super) fn on(page: PageId) -> Runtime<Shell> {
    let mut rt = conversation("");
    rt.update(|shell, _tx| {
        let open = shell.tabs.shown_mut().unwrap();
        open.resources = Some(Arc::new(lumen(open.key)));
    });
    rt.frame(FRAME_S);
    click(&mut rt, SERVER_OPTIONS_KEY);
    rt.update(move |shell, tx| shell.settings_page(page, tx));
    rt.frame(FRAME_S);
    rt
}

#[test]
fn roles_list_each_role_with_the_people_who_are_not_banned() {
    let rt = on(PageId::ServerRoles);
    assert!(shown(&rt, "settings-nav-ServerRoles"));
    assert!(shown(&rt, "settings-nav-ServerPeople"));
    assert!(shown(&rt, &RowId::CreateRole.key()));
    assert!(shown(&rt, &RowId::ServerRoleItem(moderator()).key()));
    // Lia and banned Spam hold it: one person counts.
    let tree = tree(&rt);
    assert!(tree.contains("Mod, 1 person"), "{tree}");
}

#[test]
fn a_roles_page_has_its_colour_its_people_and_all_eight_permissions() {
    let role = moderator();
    let rt = on(PageId::ServerRole(role));
    assert!(shown(&rt, &RowId::RoleName(role).key()));
    assert!(shown(
        &rt,
        &format!("{}-0090FF", RowId::RoleColour(role).key())
    ));
    assert!(shown(
        &rt,
        &format!("{}-custom", RowId::RoleColour(role).key())
    ));
    assert!(shown(&rt, &RowId::RolePeople(role).key()));
    for perm in RolePerm::ALL {
        assert!(
            shown(&rt, &RowId::RolePermission(role, perm).key()),
            "{perm:?}"
        );
    }
    assert!(shown(&rt, &RowId::DeleteRole(role).key()));
    let tree = tree(&rt);
    assert!(tree.contains("Blue"), "the colour's name: {tree}");
}

#[test]
fn people_lists_members_and_the_banned_and_a_ban_asks_first() {
    let mut rt = on(PageId::ServerPeople);
    let ban = |user| format!("{}-button", RowId::Ban(user).key());
    assert!(shown(&rt, &ban(lia())));
    assert!(shown(&rt, &ban(bia())));
    // The owner, the account itself here, has no Ban.
    let me = rt.state.tabs.shown().unwrap().key.account.user();
    assert!(!shown(&rt, &ban(me)));
    assert!(shown(&rt, &RowId::Person(me).key()));
    assert!(shown(
        &rt,
        &format!("{}-button", RowId::Unban(spam()).key())
    ));
    click(&mut rt, &ban(lia()));
    assert!(shown(&rt, &format!("{}-confirm", RowId::Ban(lia()).key())));
    assert!(tree(&rt).contains("Ban lia?"));
}

#[test]
fn the_list_search_narrows_every_list() {
    let mut rt = on(PageId::ServerPeople);
    rt.update(|shell, _tx| {
        *shell.server_list_search_mut() = rune::TextEdit::new("bi");
    });
    rt.frame(FRAME_S);
    assert!(shown(&rt, &format!("{}-button", RowId::Ban(bia()).key())));
    assert!(!shown(&rt, &format!("{}-button", RowId::Ban(lia()).key())));
    assert!(!shown(
        &rt,
        &format!("{}-button", RowId::Unban(spam()).key())
    ));
}

#[test]
fn a_colour_changed_while_a_save_runs_waits_for_its_answer_then_goes() {
    let role = moderator();
    let mut rt = on(PageId::ServerRoleColour(role));
    rt.update(move |shell, _tx| {
        let colour = crate::design::BackgroundColour {
            hue_degrees: 120.0,
            vividness: 0.5,
        };
        let serial = shell.settings().unwrap().serial();
        // A save is running: the arrow key's colour waits in the draft.
        shell.settings.as_mut().unwrap().waiting = Some(RowId::RoleColourDisc(role));
        shell.role_colour_set(role, colour);
        let edit = shell.settings().unwrap().role_colour;
        assert_eq!(edit.draft, Some((role, colour)));
        assert!(edit.queued);
        // That save answers: the queued colour is taken to be sent.
        let earlier =
            crate::settings::ServerTarget::Roles(crate::settings::scope::RolesTarget::Update {
                role,
                change: crate::settings::scope::RoleChange::Colour(Some("#0090FF".into())),
            });
        shell.server_failed_for_test(serial, RowId::RoleColourDisc(role), earlier);
        assert!(!shell.settings().unwrap().role_colour.queued);
    });
}

#[test]
fn a_role_without_all_its_permissions_is_shown_but_cannot_change() {
    let role = old_role();
    let rt = on(PageId::ServerRole(role));
    assert!(shown(&rt, &RowId::RoleLocked(role).key()));
    assert!(!shown(
        &rt,
        &RowId::RolePermission(role, RolePerm::PinMessage).key()
    ));
    let none = rt
        .elements()
        .into_iter()
        .find(|element| {
            element.key.as_deref() == Some(&format!("{}-none", RowId::RoleColour(role).key()))
        })
        .expect("the swatches still show its colour");
    assert!(!none.focusable, "but can't be pressed");
}

#[test]
fn a_colour_code_that_is_not_one_keeps_its_field_open_and_says_why() {
    let role = moderator();
    let mut rt = on(PageId::ServerRoleColour(role));
    rt.update(move |shell, tx| {
        shell.settings_edit(RowId::RoleColourHex(role), tx);
    });
    rt.frame(FRAME_S);
    rt.update(|shell, _tx| {
        let panel = shell.settings.as_mut().unwrap();
        let (_, edit) = panel.editing.as_mut().expect("the field is open");
        *edit = rune::TextEdit::new("#zz");
    });
    rt.frame(FRAME_S);
    assert!(tree(&rt).contains("Not a colour"));
    rt.update(Shell::settings_text_save);
    rt.frame(FRAME_S);
    assert!(
        rt.state.settings().unwrap().editing.is_some(),
        "still open to be fixed"
    );
}

#[test]
fn a_lone_at_sign_or_a_short_piece_of_an_id_finds_nobody() {
    for query in ["@", "0000"] {
        let mut rt = on(PageId::ServerPeople);
        rt.update(move |shell, _tx| {
            *shell.server_list_search_mut() = rune::TextEdit::new(query);
        });
        rt.frame(FRAME_S);
        assert!(
            !shown(&rt, &format!("{}-button", RowId::Ban(lia()).key())),
            "{query}"
        );
        // Each list says it has nobody, under its own key.
        assert!(
            shown(&rt, &RowId::PeopleNone(PeopleList::Members).key()),
            "{query}"
        );
        assert!(
            shown(&rt, &RowId::PeopleNone(PeopleList::Banned).key()),
            "{query}"
        );
    }
}

/// The role example's name and chip colours as drawn.
fn example_colours(rt: &Runtime<Shell>) -> (Option<rune::Color>, rune::Color) {
    let element = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key}"))
    };
    (
        element(crate::sample_frame::ROLE_EXAMPLE_NAME_KEY).text_color,
        element(crate::sample_frame::ROLE_EXAMPLE_CHIP_KEY).fill,
    )
}

#[test]
fn the_role_example_follows_its_own_colour_drag_and_goes_back_when_cancelled() {
    let role = moderator();
    let mut rt = on(PageId::ServerRoleColour(role));
    let saved = example_colours(&rt);
    // Another role's draft leaves this example alone.
    rt.update(move |shell, _tx| {
        shell.settings.as_mut().unwrap().role_colour.draft = Some((
            old_role(),
            crate::design::BackgroundColour {
                hue_degrees: 300.0,
                vividness: 1.0,
            },
        ));
    });
    settles(&mut rt);
    assert_eq!(example_colours(&rt), saved, "another role's draft");
    rt.update(|shell, _tx| shell.settings.as_mut().unwrap().role_colour.draft = None);
    rt.frame(FRAME_S);
    // A press on the disc's field away from the dot, then a drag: drawn before it lets go.
    let field = format!("settings-role-colour-{role}-field");
    let [x, y, w, h] = settings::rect(&rt, &field);
    rt.pointer_down(x + w / 2.0 - 40.0, y + h / 2.0 + 30.0);
    rt.frame(FRAME_S);
    rt.pointer_move(x + w / 2.0 - 60.0, y + h / 2.0 + 50.0);
    rt.frame(FRAME_S);
    assert!(rt.state.settings().unwrap().role_colour.draft.is_some());
    let dragged = example_colours(&rt);
    assert_ne!(dragged.0, saved.0, "the name follows the drag");
    assert_ne!(dragged.1, saved.1, "the chip follows the drag");
    // Escape cancels the drag: back to the saved colour, nothing sent.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(FRAME_S);
    assert!(rt.state.settings().unwrap().role_colour.draft.is_none());
    // The colour eases back.
    settles(&mut rt);
    assert_eq!(example_colours(&rt), saved, "back to the saved colour");
}
