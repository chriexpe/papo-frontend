//! Member/profile/role/block projections and the members pane's groups (`member_groups`);
//! fetching is on demand in the SDK, avatars and mutations are later services.

use crate::{
    PeopleListSubscription,
    hex_colour::hex_colour,
    resource_list::{self, List},
};
use papo_sdk::{ClientError, Generated, MediaSource, ResourceSnapshot, Session, UserProfile, Uuid};

/// Label from the current role definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleLabel {
    /// Stable backend role identity.
    pub id: Uuid,
    /// Backend role name.
    pub name: Option<String>,
    /// Optional backend color, as the backend stores it (`#RRGGBB`).
    pub color: Option<String>,
}

impl RoleLabel {
    /// The role's colour as sRGB, when it has a well-formed one. Moving it to a contrast floor
    /// and drawing it are the client's.
    #[must_use]
    pub fn rgb(&self) -> Option<[u8; 3]> {
        self.color.as_deref().and_then(hex_colour)
    }
}

/// Lightweight member presentation; no inline avatar bytes, presence guesses or eager full profiles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberItem {
    /// Backend user identity, never an external author's bridge identity.
    pub id: Uuid,
    /// Backend username.
    pub username: Option<String>,
    /// Backend nickname.
    pub nickname: Option<String>,
    /// Explicit role labels in backend summary order.
    pub roles: Vec<RoleLabel>,
    /// Backend banned flag, absent if not supplied.
    pub banned: Option<bool>,
}

impl MemberItem {
    /// The colour the person's name takes: that of their first role with a colour, in the
    /// backend's order (oldest role first), or none when no role has one.
    ///
    /// The backend gives roles no rank, so "the highest coloured role" cannot be told yet; every
    /// client takes the same first coloured role until it does.
    #[must_use]
    pub fn name_colour(&self) -> Option<[u8; 3]> {
        self.roles.iter().find_map(RoleLabel::rgb)
    }
}

/// Requested profile metadata with byte-heavy avatar data intentionally excluded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileItem {
    /// Person and role presentation.
    pub member: MemberItem,
    /// The admitted banner's SDK selector, without bytes or a locally constructed URL.
    /// An absent or empty backend identifier means no banner.
    pub banner_source: Option<MediaSource>,
    /// Backend biography, if supplied.
    pub description: Option<String>,
    /// Backend custom typing phrase, distinct from active channel typing.
    pub typing_phrase: Option<String>,
    /// The profile's saved status message, as the last profile read returned it; live
    /// presence may show another for this connection.
    pub status_message: Option<String>,
    /// When the person's account was created (backend RFC 3339 `created_at`), for "Member
    /// since"; clients format it.
    pub member_since: Option<String>,
}

/// Observable people resources bound to exactly one account.
#[derive(Clone)]
pub struct PeopleService {
    session: Session,
}
impl PeopleService {
    /// Shares existing account reconciliation and lifecycle.
    #[must_use]
    pub fn new(session: Session) -> Self {
        Self { session }
    }
    /// Lightweight members only; never starts a profile request.
    #[must_use]
    pub fn members(&self) -> PeopleListSubscription<MemberItem> {
        resource_list::subscribe(self.session.subscribe_resources(), List::Members, member)
    }
    /// Backend block list; membership is independent of a currently visible DM.
    #[must_use]
    pub fn blocks(&self) -> PeopleListSubscription<MemberItem> {
        resource_list::subscribe(self.session.subscribe_resources(), List::Blocks, member)
    }
    /// Current backend role definitions projected for labels; no editing operations.
    #[must_use]
    pub fn roles(&self) -> PeopleListSubscription<RoleLabel> {
        resource_list::subscribe(self.session.subscribe_resources(), List::Roles, role)
    }
    /// The members pane's Online and Offline groups over the complete roster and live presence
    /// (`member_groups`); never starts a request.
    #[must_use]
    pub fn member_groups(&self) -> crate::MemberGroupsSubscription {
        crate::member_groups::subscribe(&self.session)
    }
    /// Requested profiles only. Individual member events invalidate only the affected entry.
    #[must_use]
    pub fn profiles(&self) -> PeopleListSubscription<ProfileItem> {
        resource_list::subscribe(self.session.subscribe_resources(), List::Profiles, profile)
    }
    /// Loads only caller-requested people through SDK batches of at most fifty.
    /// # Errors
    /// Returns typed transport, generation, account or cache errors. No background roster hydration.
    pub async fn load_profiles(
        &self,
        ids: &[Uuid],
    ) -> Result<Generated<Vec<UserProfile>>, ClientError> {
        self.session.profiles(ids).await
    }
}

fn role(snapshot: &ResourceSnapshot, id: Uuid) -> RoleLabel {
    let record = snapshot.roles.get(id);
    RoleLabel {
        id,
        name: record.and_then(|role| role.name.clone()),
        color: record.and_then(|role| role.color.clone()),
    }
}

pub(crate) fn member(snapshot: &ResourceSnapshot, id: Uuid) -> MemberItem {
    let user = snapshot.users.get(id);
    let roles = user
        .and_then(|user| user.roles.as_ref())
        .into_iter()
        .flatten()
        .map(|&id| role(snapshot, id))
        .collect();
    MemberItem {
        id,
        username: user.and_then(|user| user.username.clone()),
        nickname: user.and_then(|user| user.nickname.clone()),
        banned: user.and_then(|user| user.banned),
        roles,
    }
}

/// Person `id` as a snapshot knows them, whether or not their full profile was requested.
#[must_use]
pub fn person(snapshot: &ResourceSnapshot, id: Uuid) -> MemberItem {
    member(snapshot, id)
}

/// Person `id`'s profile, once a request for it (`PeopleService::load_profiles`) reached the
/// snapshot; none before.
#[must_use]
pub fn requested_profile(snapshot: &ResourceSnapshot, id: Uuid) -> Option<ProfileItem> {
    snapshot.profiles.get(id)?;
    Some(profile(snapshot, id))
}

fn profile(snapshot: &ResourceSnapshot, id: Uuid) -> ProfileItem {
    ProfileItem {
        member: member(snapshot, id),
        banner_source: snapshot
            .profiles
            .get(id)
            .and_then(|profile| profile.banner_media.clone())
            .filter(|media| !media.is_empty())
            .map(MediaSource::Blob),
        description: snapshot
            .profiles
            .get(id)
            .and_then(|profile| profile.description.clone()),
        typing_phrase: snapshot.users.get(id).and_then(|user| user.typing.clone()),
        status_message: snapshot
            .users
            .get(id)
            .and_then(|user| user.status_message.clone()),
        member_since: snapshot
            .users
            .get(id)
            .and_then(|user| user.created_at.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::{MemberItem, RoleLabel, requested_profile};
    use papo_sdk::{MediaSource, ResourceSnapshot, SnapshotRows, UserProfile, Uuid};

    #[test]
    fn a_requested_banner_keeps_its_admitted_blob_selector_and_empty_means_absent() {
        let user = Uuid::from_u128(100);
        for banner in [None, Some(""), Some("opaque-banner-id")] {
            let snapshot = ResourceSnapshot::fictional(
                SnapshotRows {
                    profiles: vec![UserProfile {
                        id: Some(user.to_string()),
                        username: Some("profile-person".into()),
                        banner_media: banner.map(str::to_owned),
                        ..UserProfile::default()
                    }],
                    ..SnapshotRows::default()
                },
                user,
            )
            .expect("valid profile fixture");
            let profile = requested_profile(&snapshot, user).expect("requested profile");
            assert_eq!(
                profile.banner_source,
                banner
                    .filter(|media| !media.is_empty())
                    .map(|media| MediaSource::Blob(media.to_owned())),
            );
            assert!(requested_profile(&snapshot, Uuid::from_u128(101)).is_none());
        }
    }

    fn role(n: u128, color: Option<&str>) -> RoleLabel {
        RoleLabel {
            id: Uuid::from_u128(n),
            name: Some(format!("role {n}")),
            color: color.map(str::to_owned),
        }
    }

    fn member(roles: Vec<RoleLabel>) -> MemberItem {
        MemberItem {
            id: Uuid::from_u128(100),
            username: Some("lia".into()),
            nickname: None,
            roles,
            banned: None,
        }
    }

    #[test]
    fn a_name_takes_its_first_coloured_role_in_backend_order() {
        let lia = member(vec![
            role(9, None),
            role(2, Some("#4ade80")),
            role(5, Some("#ff0000")),
        ]);
        assert_eq!(lia.name_colour(), Some([0x4a, 0xde, 0x80]));
    }

    #[test]
    fn a_malformed_colour_counts_as_none() {
        let lia = member(vec![role(9, Some("green")), role(2, Some("#0000ff"))]);
        assert_eq!(lia.name_colour(), Some([0, 0, 255]));
    }

    #[test]
    fn a_name_without_a_coloured_role_takes_none() {
        assert_eq!(member(Vec::new()).name_colour(), None);
        assert_eq!(
            member(vec![role(1, None), role(2, Some(""))]).name_colour(),
            None
        );
    }
}
