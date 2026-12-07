//! The one rule for whether a message was written by someone other than the account.

use papo_api::{Uuid, wire::Message};

/// Whether the message is foreign to the account. Webhooks and bridged identities never
/// speak for a person, even if the transport supplies that person's ID alongside them.
/// A missing or malformed author is also foreign for unread and attention policy.
#[must_use]
pub fn authored_by_other(message: &Message, account_user: Uuid) -> bool {
    person_author(
        message.author_id.as_deref(),
        message.webhook_id.as_deref(),
        message.external_author.as_ref(),
    ) != Some(account_user)
}

/// The backend person who wrote a wire message or inbox row, if it has one.
pub(crate) fn person_author(
    author: Option<&str>,
    webhook: Option<&str>,
    external: Option<&papo_api::wire::ExternalAuthor>,
) -> Option<Uuid> {
    if webhook.is_some() || external.is_some() {
        return None;
    }
    author?.parse().ok()
}
