//! Whose settings the panel shows ([`Scope`]): the app's and the signed-in account's, or one
//! server's, as the account that opened them sees it. Server settings' calls answer only into a
//! panel of the same scope, so an answer never lands on another server's or account's pages.
//!
//! Also the server changes a row sends ([`ServerTarget`]), kept whole so Try again sends the
//! same change. What each does is the shell's (`shell/server_settings*.rs`).

pub(crate) use super::webhook_draft::{MadeWebhook, NewWebhookForm, WebhookTarget, WebhookToken};
use papo_sdk::{AccountId, Uuid};

/// Whose settings the panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    /// The app's pages and the account's (the account pill's ⚙).
    App,
    /// Server settings (the server pill's ⚙), for the server `0` is an account on.
    Server(AccountId),
}

impl Scope {
    /// The account server settings act as, when it is server settings.
    pub(crate) fn server_account(self) -> Option<AccountId> {
        match self {
            Scope::App => None,
            Scope::Server(account) => Some(account),
        }
    }
}

/// A channel's kind, as a new channel is made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum NewChannelKind {
    #[default]
    Text,
    Voice,
}

impl NewChannelKind {
    /// The backend's `type`.
    pub(crate) fn wire(self) -> &'static str {
        match self {
            NewChannelKind::Text => "text",
            NewChannelKind::Voice => "voice",
        }
    }
}

/// One of a channel's access switches (`docs/design.md` §8: Access for each role).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum AccessBit {
    Read,
    Send,
    Delete,
    Voice,
}

/// A role's access to a channel, as the backend stores it.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the backend's four independent channel permission bits"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Access {
    pub(crate) read: bool,
    pub(crate) send: bool,
    pub(crate) delete: bool,
    pub(crate) voice: bool,
}

impl Access {
    pub(crate) fn get(self, bit: AccessBit) -> bool {
        match bit {
            AccessBit::Read => self.read,
            AccessBit::Send => self.send,
            AccessBit::Delete => self.delete,
            AccessBit::Voice => self.voice,
        }
    }

    pub(crate) fn with(mut self, bit: AccessBit, on: bool) -> Access {
        match bit {
            AccessBit::Read => self.read = on,
            AccessBit::Send => self.send = on,
            AccessBit::Delete => self.delete = on,
            AccessBit::Voice => self.voice = on,
        }
        self
    }
}

/// One of a role's eight permissions (`RolePermissions`), as the backend names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RolePerm {
    ManageServer,
    ManageChannels,
    ManageRoles,
    ManageWebhooks,
    BanMembers,
    PinMessage,
    EveryoneMessage,
    SendAttachment,
}

impl RolePerm {
    pub(crate) const ALL: [RolePerm; 8] = [
        RolePerm::ManageServer,
        RolePerm::ManageChannels,
        RolePerm::ManageRoles,
        RolePerm::ManageWebhooks,
        RolePerm::BanMembers,
        RolePerm::PinMessage,
        RolePerm::EveryoneMessage,
        RolePerm::SendAttachment,
    ];

    pub(crate) fn get(self, grants: RoleGrants) -> bool {
        match self {
            RolePerm::ManageServer => grants.manage_server,
            RolePerm::ManageChannels => grants.manage_channels,
            RolePerm::ManageRoles => grants.manage_roles,
            RolePerm::ManageWebhooks => grants.manage_webhooks,
            RolePerm::BanMembers => grants.ban_members,
            RolePerm::PinMessage => grants.pin_message,
            RolePerm::EveryoneMessage => grants.everyone_message,
            RolePerm::SendAttachment => grants.send_attachment,
        }
    }

    pub(crate) fn with(self, mut grants: RoleGrants, on: bool) -> RoleGrants {
        match self {
            RolePerm::ManageServer => grants.manage_server = on,
            RolePerm::ManageChannels => grants.manage_channels = on,
            RolePerm::ManageRoles => grants.manage_roles = on,
            RolePerm::ManageWebhooks => grants.manage_webhooks = on,
            RolePerm::BanMembers => grants.ban_members = on,
            RolePerm::PinMessage => grants.pin_message = on,
            RolePerm::EveryoneMessage => grants.everyone_message = on,
            RolePerm::SendAttachment => grants.send_attachment = on,
        }
        grants
    }
}

pub(crate) use papo_sdk::operations::roles::RoleGrants;

/// A server settings change, as sent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ServerTarget {
    /// The server's name.
    Name(String),
    /// The server's image, as the editor saved it.
    Image(crate::settings::ProfilePicture),
    /// The server's image removed.
    RemoveImage,
    /// Access: public (which also clears the password), or private with this password.
    Access {
        public: bool,
        password: Option<ServerPassword>,
    },
    /// A new channel or category.
    CreateChannel {
        name: String,
        kind: Option<NewChannelKind>,
        parent: Option<Uuid>,
    },
    /// A channel's name and topic.
    UpdateChannel {
        channel: Uuid,
        name: String,
        topic: Option<String>,
    },
    /// A channel moved from position `from` to `to` (1-based, server-wide), its category as
    /// `category` says.
    MoveChannel {
        channel: Uuid,
        from: i64,
        to: i64,
        category: CategoryMove,
    },
    /// A role's access to a channel set.
    ChannelAccess {
        channel: Uuid,
        role: Uuid,
        access: Access,
    },
    /// A role taken off a channel's list.
    ChannelRoleRemoved { channel: Uuid, role: Uuid },
    /// A channel or category deleted.
    DeleteChannel(Uuid),
    /// A role's or a person's change (Roles, People and moderation).
    Roles(RolesTarget),
    /// A custom emoji added from a picture (with its editor's turn and crop), or deleted.
    Emoji(EmojiTarget),
    /// A webhook created, renamed, given or cleared an image, or revoked.
    Webhook(WebhookTarget),
}

/// A custom emoji's change.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum EmojiTarget {
    Create {
        name: String,
        /// Boxed: a picture with its whole edit is far larger than a deletion.
        picture: Box<super::ProfilePicture>,
    },
    Delete(Uuid),
}

/// Add emoji's form before it is sent: the name as typed, and the picture once chosen.
pub(crate) struct EmojiDraft {
    pub(crate) name: rune::TextEdit,
    pub(crate) picture: Option<DraftPicture>,
}

impl Default for EmojiDraft {
    fn default() -> Self {
        EmojiDraft {
            name: rune::TextEdit::new(""),
            picture: None,
        }
    }
}

/// Add emoji's chosen picture: what is sent (the staged file and the editor's cut), and how
/// its slot shows it (the picture decoded, with its size as displayed, cut the same way).
#[derive(Clone)]
pub(crate) struct DraftPicture {
    pub(crate) picture: super::ProfilePicture,
    pub(crate) preview: Option<rune::Image>,
    pub(crate) size_px: (u32, u32),
}

/// A role's or a person's change.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RolesTarget {
    /// A new role, with no colour and no permission.
    Create(String),
    /// One thing about a role. The backend replaces a role whole, so the rest is read from
    /// the account's resources when it is sent: a retry never brings back what changed since.
    Update {
        role: Uuid,
        change: RoleChange,
    },
    Delete(Uuid),
    /// A role given to someone, or taken from them.
    Assign {
        role: Uuid,
        user: Uuid,
        on: bool,
    },
    /// Someone banned, or let back.
    Ban {
        user: Uuid,
        banned: bool,
    },
}

/// What changes about a role.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RoleChange {
    Name(String),
    /// `#RRGGBB`, or none for no colour.
    Colour(Option<String>),
    Permission(RolePerm, bool),
}

/// A role as the backend takes it whole: its name, colour and permissions.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WholeRole {
    pub(crate) name: String,
    pub(crate) colour: Option<String>,
    pub(crate) grants: RoleGrants,
}

impl RoleChange {
    /// `role` with this change made.
    pub(crate) fn applied(&self, mut role: WholeRole) -> WholeRole {
        match self {
            RoleChange::Name(name) => role.name.clone_from(name),
            RoleChange::Colour(colour) => role.colour.clone_from(colour),
            RoleChange::Permission(perm, on) => role.grants = perm.with(role.grants, *on),
        }
        role
    }
}

/// A role's eight permissions, when the backend's record has every one: an update replaces
/// them all, so a role missing one can't be changed from here.
pub(crate) fn grants_of(flags: &papo_sdk::RoleFlags) -> Option<RoleGrants> {
    Some(RoleGrants {
        manage_server: flags.manage_server?,
        manage_channels: flags.manage_channels?,
        manage_roles: flags.manage_roles?,
        manage_webhooks: flags.manage_webhooks?,
        ban_members: flags.ban_members?,
        pin_message: flags.pin_message?,
        everyone_message: flags.everyone_message?,
        send_attachment: flags.send_attachment?,
    })
}

impl ServerTarget {
    /// Whether it changes the server's password, which signs every session out at the backend
    /// (setting one, or going public, which clears it): this one too.
    pub(crate) fn signs_everyone_out(&self) -> bool {
        matches!(self, ServerTarget::Access { .. })
    }
}

/// A server password on its way: never written out by `Debug`, so no log can hold it.
#[derive(Clone, PartialEq)]
pub(crate) struct ServerPassword(pub(crate) String);

impl std::fmt::Debug for ServerPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ServerPassword(…)")
    }
}

/// A role's colour while it changes on its disc: drawn from the draft until the backend holds
/// it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct RoleColourEdit {
    /// The role and its colour as drawn.
    pub(crate) draft: Option<(Uuid, crate::design::BackgroundColour)>,
    /// Where the dragged dot started.
    pub(crate) origin: Option<crate::design::BackgroundColour>,
    /// The draft changed while a call ran: it is saved when that call answers.
    pub(crate) queued: bool,
}

/// Which list of people a line closes (each list's "No one" and "And N more" are its own).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PeopleList {
    Members,
    Banned,
    /// The search's people without the role.
    Give,
    /// The role's people.
    Holders,
}

/// What a move does to a channel's category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CategoryMove {
    /// It stays in its category, or in none.
    Keep,
    /// It goes into this category.
    Into(Uuid),
    /// It leaves its category.
    Out,
}

/// New channel's form before it is sent.
#[derive(Clone, Default)]
pub(crate) struct NewChannelForm {
    pub(crate) name: rune::TextEdit,
    pub(crate) kind: NewChannelKind,
    /// Its category, if any.
    pub(crate) parent: Option<Uuid>,
}

#[cfg(test)]
mod tests {
    use super::{RoleChange, RoleGrants, RolePerm, WholeRole};

    fn moderator() -> WholeRole {
        WholeRole {
            name: "Mod".to_owned(),
            colour: Some("#0090FF".to_owned()),
            grants: RoleGrants {
                pin_message: true,
                ..RoleGrants::default()
            },
        }
    }

    #[test]
    fn a_role_change_keeps_everything_else_the_role_has_now() {
        let renamed = RoleChange::Name("Mods".to_owned()).applied(moderator());
        assert_eq!(renamed.name, "Mods");
        assert_eq!(renamed.colour.as_deref(), Some("#0090FF"));
        assert!(renamed.grants.pin_message);
        let switched = RoleChange::Permission(RolePerm::ManageRoles, true).applied(moderator());
        assert!(switched.grants.manage_roles && switched.grants.pin_message);
        let plain = RoleChange::Colour(None).applied(moderator());
        assert_eq!(plain.colour, None);
        assert_eq!(plain.name, "Mod");
    }
}
