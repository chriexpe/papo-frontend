//! The panel's pages (`docs/design.md` §8): the app's and account's, and server settings',
//! each a nav page or a sub-page of one; which is whose parent, and the order the search looks
//! through them.
//!
//! Owns the pages' identity; what each holds is `rows`'.

/// A page of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PageId {
    /// The account's profile: the nav's subject tile.
    Profile,
    Privacy,
    /// Privacy and security › Blocked people.
    Blocked,
    /// Privacy and security › Change password.
    Password,
    Appearance,
    /// Appearance › Background colour.
    Background,
    /// Appearance › Shape and type.
    Shape,
    Conversations,
    /// Conversations › Message highlights.
    Highlights,
    /// The account's notification switches; channel modes are on the
    /// server card.
    Notifications,
    /// Voice and video (§17.9): the devices, volumes and calls.
    Voice,
    General,
    /// General › Trusted domains.
    Trusted,
    /// General › Embedded players.
    Players,
    Diagnostics,
    /// Server settings' Overview: the nav's subject tile.
    ServerOverview,
    /// Overview › Server password.
    ServerPassword,
    /// Server settings › Channels.
    ServerChannels,
    /// Channels › New channel.
    ServerNewChannel,
    /// Channels › one channel or category.
    ServerChannel(papo_sdk::Uuid),
    /// Server settings › Roles.
    ServerRoles,
    /// Roles › one role.
    ServerRole(papo_sdk::Uuid),
    /// A role › People with this role.
    ServerRolePeople(papo_sdk::Uuid),
    /// A role › its colour on the disc, with the colour's field.
    ServerRoleColour(papo_sdk::Uuid),
    /// Server settings › People and moderation.
    ServerPeople,
    /// Server settings › Emoji.
    ServerEmoji,
    /// Server settings › Webhooks.
    ServerWebhooks,
    /// Server settings › Audit log.
    ServerAudit,
    /// Webhooks › New webhook.
    ServerNewWebhook,
    /// Webhooks › one webhook.
    ServerWebhook(papo_sdk::Uuid),
}

impl PageId {
    /// Every page, nav pages first and in the nav's order: what the search
    /// looks through.
    pub(crate) const ALL: [PageId; 15] = [
        PageId::Profile,
        PageId::Privacy,
        PageId::Appearance,
        PageId::Conversations,
        PageId::Notifications,
        PageId::Voice,
        PageId::General,
        PageId::Diagnostics,
        PageId::Blocked,
        PageId::Password,
        PageId::Background,
        PageId::Shape,
        PageId::Highlights,
        PageId::Trusted,
        PageId::Players,
    ];

    /// The account's pages, in the nav's order (Profile is its tile).
    pub(crate) const ACCOUNT: [PageId; 2] = [PageId::Profile, PageId::Privacy];

    /// The App pages in the nav, in order.
    pub(crate) const NAV: [PageId; 6] = [
        PageId::Appearance,
        PageId::Conversations,
        PageId::Notifications,
        PageId::Voice,
        PageId::General,
        PageId::Diagnostics,
    ];

    /// The page a sub-page's ← goes back to.
    pub(crate) fn parent(self) -> Option<PageId> {
        match self {
            PageId::Profile
            | PageId::Privacy
            | PageId::Appearance
            | PageId::Conversations
            | PageId::Notifications
            | PageId::Voice
            | PageId::General
            | PageId::Diagnostics
            | PageId::ServerOverview
            | PageId::ServerChannels
            | PageId::ServerRoles
            | PageId::ServerPeople
            | PageId::ServerEmoji
            | PageId::ServerWebhooks
            | PageId::ServerAudit => None,
            PageId::ServerNewWebhook | PageId::ServerWebhook(_) => Some(PageId::ServerWebhooks),
            PageId::Background | PageId::Shape => Some(PageId::Appearance),
            PageId::Highlights => Some(PageId::Conversations),
            PageId::Trusted | PageId::Players => Some(PageId::General),
            PageId::Blocked | PageId::Password => Some(PageId::Privacy),
            PageId::ServerPassword => Some(PageId::ServerOverview),
            PageId::ServerNewChannel | PageId::ServerChannel(_) => Some(PageId::ServerChannels),
            PageId::ServerRole(_) => Some(PageId::ServerRoles),
            PageId::ServerRolePeople(role) | PageId::ServerRoleColour(role) => {
                Some(PageId::ServerRole(role))
            }
        }
    }

    /// The nav page it belongs to, however deep it sits (a role's people are two down).
    pub(crate) fn nav(self) -> PageId {
        let mut page = self;
        while let Some(parent) = page.parent() {
            page = parent;
        }
        page
    }

    /// Whether it is one of the account's pages, which need a signed-in
    /// account.
    pub(crate) fn of_account(self) -> bool {
        PageId::ACCOUNT.contains(&self.nav())
    }
}
