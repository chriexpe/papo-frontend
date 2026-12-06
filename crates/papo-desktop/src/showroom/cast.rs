//! The showroom's server and people: the sample Papo server, its four text channels and its
//! sound-check room, the six people who talk there (Dani is you) and their roles, admitted
//! through the SDK's own converters (`ResourceSnapshot::fictional`), so names, role colours and
//! mentions resolve exactly as an account's do.
//!
//! Owns the fixed identities every sample message points at; what they say is the channels'.

use std::sync::Arc;

use papo_sdk::{Channel, ResourceSnapshot, Role, SnapshotRows, UserProfile, UserSummary, Uuid};
use serde_json::json;

use crate::strings;

/// The prefix every sample identity carries ("papo", then a version-4 layout), so none can
/// collide with a server's.
const SAMPLE_BASE: u128 = 0x7061_706f_0000_4000_8000_0000_0000_0000;

/// Sample identity `n`.
pub(super) const fn id(n: u128) -> Uuid {
    Uuid::from_u128(SAMPLE_BASE | n)
}

/// The sample server.
pub(crate) const SERVER: Uuid = id(0x001);

/// Cecília: the server's owner, who keeps the archive.
pub(crate) const CECILIA: Uuid = id(0x101);
/// Bia: design.
pub(super) const BIA: Uuid = id(0x102);
/// Nando: implementation.
pub(crate) const NANDO: Uuid = id(0x103);
/// Íris: Android and testing.
pub(super) const IRIS: Uuid = id(0x104);
/// Ravi: media, calls and testing.
pub(super) const RAVI: Uuid = id(0x105);
/// Dani: you, new to the server.
pub(crate) const DANI: Uuid = id(0x106);
/// Papo Notes: the server's app (a webhook), which posts with the APP badge.
pub(super) const PAPO_NOTES: Uuid = id(0x107);

const ROLE_ARCHIVE: Uuid = id(0x201);
const ROLE_DESIGN: Uuid = id(0x202);
const ROLE_DEVELOPMENT: Uuid = id(0x203);
const ROLE_TESTING: Uuid = id(0x204);

/// `#general`.
pub(crate) const GENERAL: Uuid = id(0x301);
/// `#archive`.
pub(crate) const ARCHIVE: Uuid = id(0x302);
/// `#development`.
pub(crate) const DEVELOPMENT: Uuid = id(0x303);
/// `#testing`.
pub(crate) const TESTING: Uuid = id(0x304);
/// The sound-check room: drawn in the channel list only, never joined.
pub(crate) const SOUND_CHECK: Uuid = id(0x305);

/// When the server and its people were created: fixed, so nothing depends on the clock.
const CREATED_AT: &str = "2026-09-01T12:00:00Z";

/// The people, the roles and the channels in the current language, as one snapshot seen by
/// Dani.
pub(super) fn snapshot() -> Arc<ResourceSnapshot> {
    // The rows are this module's own: a refusal is a fault here, which the tests catch. The
    // showroom still draws (names fall back to "Someone") rather than failing the app.
    let snapshot = ResourceSnapshot::fictional(rows(), DANI).unwrap_or_else(|rejection| {
        log::warn!("the showroom's people were refused: {rejection:?}");
        ResourceSnapshot::empty(papo_sdk::Generation::FICTIONAL)
    });
    Arc::new(snapshot)
}

/// The wire rows the snapshot is admitted from.
pub(super) fn rows() -> SnapshotRows {
    SnapshotRows {
        // The wire type is the SDK's own, unnamed outside it: the field gives it.
        server: super::wire::wire_row!(server()),
        channels: channels(),
        roles: roles(),
        members: people().iter().filter_map(Person::summary).collect(),
        profiles: people().iter().filter_map(Person::profile).collect(),
        dms: Vec::new(),
        blocks: Vec::new(),
    }
}

/// The text channels in the order the channel list shows them, with their names.
pub(crate) fn text_channels() -> [(Uuid, &'static str); 4] {
    [
        (GENERAL, strings::showroom_channel_general()),
        (ARCHIVE, strings::showroom_channel_archive()),
        (DEVELOPMENT, strings::showroom_channel_development()),
        (TESTING, strings::showroom_channel_testing()),
    ]
}

/// The server's row as the wire sends it (`GET /server`).
fn server() -> serde_json::Value {
    json!({
        "id": SERVER.to_string(),
        "name": strings::showroom_server(),
        "owner_id": CECILIA.to_string(),
        "owner_username": "cecilia",
        "public": true,
        "created_at": CREATED_AT,
        "member_count": 6,
    })
}

fn channels() -> Vec<Channel> {
    let text = text_channels()
        .into_iter()
        .zip(0..)
        .map(|((id, name), position)| (id, name, "text", position));
    let room = (
        SOUND_CHECK,
        strings::showroom_channel_sound_check(),
        "voice",
        4,
    );
    text.chain([room])
        .filter_map(|(id, name, kind, position)| {
            super::wire::wire_row!(json!({
                "id": id.to_string(),
                "name": name,
                "type": kind,
                "position": position,
                // No role listed: open to everyone, as the backend sends it.
                "permissions": [],
                "created_at": CREATED_AT,
            }))
        })
        .collect()
}

/// The roles with their colours; names in the current language.
fn roles() -> Vec<Role> {
    [
        (ROLE_ARCHIVE, strings::showroom_role_archive(), "#d9a441"),
        (ROLE_DESIGN, strings::showroom_role_design(), "#e46fa8"),
        (
            ROLE_DEVELOPMENT,
            strings::showroom_role_development(),
            "#5b9cf0",
        ),
        (ROLE_TESTING, strings::showroom_role_testing(), "#4cb782"),
    ]
    .into_iter()
    .filter_map(|(id, name, colour)| {
        super::wire::wire_row!(json!({
            "id": id.to_string(),
            "name": name,
            "color": colour,
            // A role that only names and colours people: it grants nothing.
            "permissions": {},
            "created_at": CREATED_AT,
        }))
    })
    .collect()
}

/// One of the server's people.
struct Person {
    id: Uuid,
    username: &'static str,
    name: &'static str,
    roles: &'static [Uuid],
    status: &'static str,
}

impl Person {
    /// The fields a summary and a profile share, as the wire sends them.
    fn fields(&self) -> serde_json::Value {
        let roles: Vec<serde_json::Value> = self
            .roles
            .iter()
            .map(|role| json!({ "id": role.to_string() }))
            .collect();
        json!({
            "id": self.id.to_string(),
            "username": self.username,
            "nickname": self.name,
            "status": self.status,
            "created_at": CREATED_AT,
            "roles": roles,
        })
    }

    fn summary(&self) -> Option<UserSummary> {
        super::wire::wire_row!(self.fields())
    }

    fn profile(&self) -> Option<UserProfile> {
        super::wire::wire_row!(self.fields())
    }
}

/// Person `person`'s display name and username, if one of the server's.
pub(crate) fn name_of(person: Uuid) -> Option<(&'static str, &'static str)> {
    people()
        .into_iter()
        .find(|candidate| candidate.id == person)
        .map(|found| (found.name, found.username))
}

/// How many people the server has.
pub(crate) const PEOPLE: usize = 6;

/// The people, in roster order. Names are names, the same in every language.
fn people() -> [Person; PEOPLE] {
    [
        Person {
            id: CECILIA,
            username: "cecilia",
            name: "Cecília",
            roles: &[ROLE_ARCHIVE],
            status: "online",
        },
        Person {
            id: BIA,
            username: "bia",
            name: "Bia",
            roles: &[ROLE_DESIGN],
            status: "online",
        },
        Person {
            id: NANDO,
            username: "nando",
            name: "Nando",
            roles: &[ROLE_DEVELOPMENT],
            status: "busy",
        },
        Person {
            id: IRIS,
            username: "iris",
            name: "Íris",
            roles: &[ROLE_TESTING],
            status: "online",
        },
        Person {
            id: RAVI,
            username: "ravi",
            name: "Ravi",
            roles: &[ROLE_TESTING],
            status: "away",
        },
        Person {
            id: DANI,
            username: "dani",
            name: "Dani",
            roles: &[],
            status: "online",
        },
    ]
}
