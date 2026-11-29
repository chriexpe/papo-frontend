//! Author names in their role's colour (`docs/design.md` §4, Role colours): a name whose author
//! has a coloured role draws in that colour fitted to the floors; any other name keeps
//! `text.primary`.

use std::sync::Arc;

use imbl::Vector;
use papo_sdk::{Generation, ResourceSnapshot, Role, RoleSummary, UserSummary, Uuid};

use super::{find_part, key, message, runtime, until_idle};
use crate::design::{Look, MessageLayout, Theme, role_ink, srgb8};

/// Too dark to read on Graphite as it is: the name draws it lighter.
const DARK_GREEN: [u8; 3] = [0x20, 0x4a, 0x2a];

/// Role `n`, from JSON: the SDK does not re-export the wire's permissions type.
fn role(n: u128, colour: Option<&str>) -> Role {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(n).to_string(),
        "name": format!("role {n}"),
        "color": colour,
        "permissions": {},
    }))
    .unwrap()
}

fn member(id: Uuid, roles: &[u128]) -> UserSummary {
    UserSummary {
        id: Some(id.to_string()),
        username: Some(format!("user-{}", id.as_u128())),
        roles: Some(
            roles
                .iter()
                .map(|n| RoleSummary {
                    id: Some(Uuid::from_u128(*n).to_string()),
                    ..RoleSummary::default()
                })
                .collect(),
        ),
        ..UserSummary::default()
    }
}

#[test]
fn a_name_takes_its_role_colour_and_a_plain_one_stays_primary() {
    let coloured = Uuid::from_u128(0xa1);
    let plain = Uuid::from_u128(0xb2);
    let own = key().account.user();
    let resources = ResourceSnapshot::fixture(
        Generation::for_test(1),
        None,
        Vec::new(),
        vec![role(1, None), role(2, Some("#204a2a"))],
        vec![
            member(own, &[]),
            member(coloured, &[1, 2]),
            member(plain, &[1]),
        ],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        own,
    )
    .unwrap();
    let items: Vector<_> = [
        message(1, &coloured.to_string(), 60, "hello"),
        message(2, &plain.to_string(), 120, "hi"),
    ]
    .into_iter()
    .collect();
    let mut rt = runtime(items, MessageLayout::default());
    rt.update(|host, _tx| host.open.resources = Some(Arc::new(resources)));
    // A name that changes colour eases into it.
    until_idle(&mut rt);
    let palette = Look::new(Theme::Graphite).palette;
    let colour = |n| find_part(&rt, n, "name").and_then(|name| name.text_color);
    let ink = role_ink(DARK_GREEN, &palette);
    assert_ne!(ink, srgb8(DARK_GREEN), "fitted, not the raw colour");
    assert_eq!(colour(1), Some(ink));
    assert_eq!(colour(2), Some(palette.text_primary));
}
