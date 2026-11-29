//! The signed-in account's own profile, as Settings › Profile shows and
//! edits it (`docs/design.md` §8): nickname, status line, about, typing
//! phrase, roles and since when, read from the account's resource
//! snapshot.
//!
//! The backend replaces nickname, status line and about together, so the
//! page edits a text row only once the profile has been read back
//! (`known`); the SDK merges each change over what the server holds
//! (`change_profile`). Owns only the reading; the rows are `settings`',
//! saving the shell's (`shell/settings_account`).

use papo_sdk::{ResourceSnapshot, Uuid};
use papo_sdk_ui::{RoleLabel, person, requested_profile};

/// What the account's resources say about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OwnProfile {
    pub(crate) nickname: Option<String>,
    pub(crate) username: Option<String>,
    /// The profile's saved status line.
    pub(crate) status: Option<String>,
    pub(crate) about: Option<String>,
    pub(crate) typing: Option<String>,
    pub(crate) roles: Vec<RoleTag>,
    /// When the account was created, as the backend writes it.
    pub(crate) since: Option<String>,
    /// The profile has been read back, so its text rows can be edited.
    pub(crate) known: bool,
    /// A banner is set: it can be removed.
    pub(crate) has_banner: bool,
}

impl OwnProfile {
    /// `me`'s profile in `snapshot`.
    pub(crate) fn of(snapshot: &ResourceSnapshot, me: Uuid) -> OwnProfile {
        let member = person(snapshot, me);
        let profile = requested_profile(snapshot, me);
        let text = |field: Option<String>| field.filter(|text| !text.trim().is_empty());
        OwnProfile {
            nickname: text(member.nickname.clone()),
            username: member.username.clone(),
            roles: RoleTag::all(&member.roles),
            known: profile.is_some(),
            has_banner: snapshot
                .profiles
                .get(me)
                .and_then(|profile| profile.banner_media.as_deref())
                .is_some_and(|media| !media.is_empty()),
            status: text(
                profile
                    .as_ref()
                    .and_then(|profile| profile.status_message.clone()),
            ),
            about: text(
                profile
                    .as_ref()
                    .and_then(|profile| profile.description.clone()),
            ),
            typing: text(
                profile
                    .as_ref()
                    .and_then(|profile| profile.typing_phrase.clone()),
            ),
            since: profile.and_then(|profile| profile.member_since),
        }
    }
}

/// A role as its chip shows it: its name, and its colour when it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RoleTag {
    pub(crate) name: String,
    /// 8-bit sRGB, from the server's `#RRGGBB`.
    pub(crate) colour: Option<[u8; 3]>,
}

impl RoleTag {
    /// The named ones of `roles`, in the backend's order.
    pub(crate) fn all(roles: &[RoleLabel]) -> Vec<RoleTag> {
        roles
            .iter()
            .filter_map(|role| {
                Some(RoleTag {
                    name: role.name.clone()?,
                    colour: role.rgb(),
                })
            })
            .collect()
    }
}
