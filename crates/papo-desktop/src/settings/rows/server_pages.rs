//! Which server settings pages an account sees (`docs/design.md` §8): each page's gate is the
//! backend's for what the page changes, and the server pill's ⚙ shows when any page is
//! allowed. Owns the gates; the pages are their own modules'.

use papo_sdk_ui::ServerCapabilities;

use crate::settings::PageId;

/// The server settings pages in the nav, in its order.
const SERVER_PAGES: [PageId; 7] = [
    PageId::ServerOverview,
    PageId::ServerChannels,
    PageId::ServerRoles,
    PageId::ServerPeople,
    PageId::ServerEmoji,
    PageId::ServerWebhooks,
    PageId::ServerAudit,
];

/// Whether `page` (or the nav page it sits under) may show to an account that can `can`: each
/// page's gate is the backend's for what it changes.
pub(crate) fn page_allowed(can: ServerCapabilities, page: PageId) -> bool {
    match page.nav() {
        // The backend reads the audit log to those who manage the server.
        PageId::ServerOverview | PageId::ServerEmoji | PageId::ServerAudit => can.manage_server,
        PageId::ServerChannels => can.manage_channels,
        PageId::ServerRoles => can.manage_roles,
        PageId::ServerPeople => can.ban_nonowner,
        PageId::ServerWebhooks => can.manage_webhooks,
        _ => false,
    }
}

/// The server settings pages an account that can `can` sees, in the nav's order; none means no
/// ⚙ on the server pill.
pub(crate) fn server_pages(can: ServerCapabilities) -> Vec<PageId> {
    SERVER_PAGES
        .into_iter()
        .filter(|page| page_allowed(can, *page))
        .collect()
}

#[cfg(test)]
mod tests {
    use papo_sdk_ui::ServerCapabilities;

    use super::server_pages;
    use crate::settings::PageId;

    const NONE: ServerCapabilities = ServerCapabilities {
        manage_server: false,
        manage_channels: false,
        manage_roles: false,
        manage_webhooks: false,
        ban_nonowner: false,
        reset_other_password: false,
    };

    #[test]
    fn a_role_that_only_manages_webhooks_or_roles_has_its_page() {
        let webhooks = ServerCapabilities {
            manage_webhooks: true,
            ..NONE
        };
        assert_eq!(server_pages(webhooks), vec![PageId::ServerWebhooks]);
        let roles = ServerCapabilities {
            manage_roles: true,
            ..NONE
        };
        assert_eq!(server_pages(roles), vec![PageId::ServerRoles]);
        assert!(server_pages(NONE).is_empty(), "no page, no ⚙");
    }
}
