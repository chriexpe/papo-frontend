//! Lightweight people records; profile hydration and role policy remain in the shared service.

use papo_sdk_ui as ui;

/// Selects the shared nickname/username display label without inventing localized fallback text.
/// Blank nicknames retain the SDK's admission semantics; missing names remain absent.
#[uniffi::export]
#[must_use]
pub fn display_name(nickname: &Option<String>, username: &Option<String>) -> Option<String> {
    ui::display_name(nickname.as_deref(), username.as_deref()).map(str::to_owned)
}

/// Native colour components, interpreted as sRGB.
#[derive(Clone, uniffi::Record)]
pub struct FfiRgb {
    /// Red component in 0…255.
    pub red: u8,
    /// Green component in 0…255.
    pub green: u8,
    /// Blue component in 0…255.
    pub blue: u8,
}
impl From<[u8; 3]> for FfiRgb {
    fn from(value: [u8; 3]) -> Self {
        Self {
            red: value[0],
            green: value[1],
            blue: value[2],
        }
    }
}

/// Backend role label in its original summary order.
#[derive(Clone, uniffi::Record)]
pub struct FfiRoleLabel {
    /// Stable backend role UUID.
    pub id: String,
    /// Backend display name, when supplied.
    pub name: Option<String>,
    /// Original colour string, without normalizing missing or malformed input.
    pub color: Option<String>,
    /// Parsed shared sRGB evidence; absent when the original colour cannot be interpreted.
    pub rgb: Option<FfiRgb>,
}
impl From<&ui::RoleLabel> for FfiRoleLabel {
    fn from(value: &ui::RoleLabel) -> Self {
        Self {
            id: value.id.to_string(),
            name: value.name.clone(),
            color: value.color.clone(),
            rgb: value.rgb().map(Into::into),
        }
    }
}

/// A person without byte-heavy avatar/profile data or fabricated online state.
#[derive(Clone, uniffi::Record)]
pub struct FfiMemberItem {
    /// Stable backend person UUID.
    pub id: String,
    /// Confirmed account username, when known.
    pub username: Option<String>,
    /// Confirmed display nickname, when supplied.
    pub nickname: Option<String>,
    /// Ordered role summaries; this does not fetch role members.
    pub roles: Vec<FfiRoleLabel>,
    /// Known ban state; absent remains unknown.
    pub banned: Option<bool>,
    /// Shared first applicable role colour, including its confirmed ordering rule.
    pub name_colour: Option<FfiRgb>,
}
impl From<&ui::MemberItem> for FfiMemberItem {
    fn from(value: &ui::MemberItem) -> Self {
        Self {
            id: value.id.to_string(),
            username: value.username.clone(),
            nickname: value.nickname.clone(),
            roles: value.roles.iter().map(Into::into).collect(),
            banned: value.banned,
            name_colour: value.name_colour().map(Into::into),
        }
    }
}

/// Metadata returned only after an explicit SDK profile request.
#[derive(Clone, uniffi::Record)]
pub struct FfiProfileItem {
    /// The same lightweight identity and role presentation as other member surfaces.
    pub member: FfiMemberItem,
    /// Profile description, when supplied.
    pub description: Option<String>,
    /// User's custom typing text, when supplied.
    pub typing_phrase: Option<String>,
    /// Profile status message, when supplied.
    pub status_message: Option<String>,
    /// Original backend membership timestamp.
    pub member_since: Option<String>,
    /// Admitted account-authorized banner; image access still belongs to the original session.
    pub banner_source: Option<crate::media_source::FfiMediaSource>,
}
impl From<&ui::ProfileItem> for FfiProfileItem {
    fn from(value: &ui::ProfileItem) -> Self {
        Self {
            member: (&value.member).into(),
            description: value.description.clone(),
            typing_phrase: value.typing_phrase.clone(),
            status_message: value.status_message.clone(),
            member_since: value.member_since.clone(),
            banner_source: value.banner_source.clone().map(Into::into),
        }
    }
}
