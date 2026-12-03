//! Whose settings the panel shows ([`Scope`]): the app's and the signed-in account's, or one
//! server's, as the account that opened them sees it. Server settings' calls answer only into a
//! panel of the same scope, so an answer never lands on another server's or account's pages.
//!
//! Also the server changes a row sends ([`ServerTarget`]), kept whole so Try again sends the
//! same change. What each does is the shell's (`shell/server_settings*.rs`).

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
