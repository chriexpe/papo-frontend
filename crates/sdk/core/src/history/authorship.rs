//! Person authorship shared by reading, attention policy and historical reply evidence.

use papo_api::{
    Uuid,
    wire::{ExternalAuthor, Message},
};

enum Author {
    Person(Uuid),
    External,
    Unknown,
}

fn classify(
    author: Option<&str>,
    webhook: Option<&str>,
    external: Option<&ExternalAuthor>,
) -> Author {
    if webhook.is_some() || external.is_some() {
        Author::External
    } else {
        author
            .and_then(|id| id.parse().ok())
            .map_or(Author::Unknown, Author::Person)
    }
}

/// Whether the message is foreign to the account. Webhooks and bridged identities never
/// speak for a person, even if the transport supplies that person's ID alongside them.
/// A missing or malformed author is also foreign for unread and attention policy.
#[must_use]
pub fn authored_by_other(message: &Message, account_user: Uuid) -> bool {
    authored_by_account(message, account_user) != Some(true)
}

/// A held parent with a redacted author supplies no reply classification. An explicitly
/// external parent is known to have been written by someone other than the local account.
pub(super) fn authored_by_account(message: &Message, account_user: Uuid) -> Option<bool> {
    match classify(
        message.author_id.as_deref(),
        message.webhook_id.as_deref(),
        message.external_author.as_ref(),
    ) {
        Author::Person(user) => Some(user == account_user),
        Author::External => Some(false),
        Author::Unknown => None,
    }
}

/// The backend person who wrote a wire message or inbox row, if it has one.
pub(crate) fn person_author(
    author: Option<&str>,
    webhook: Option<&str>,
    external: Option<&ExternalAuthor>,
) -> Option<Uuid> {
    match classify(author, webhook, external) {
        Author::Person(user) => Some(user),
        Author::External | Author::Unknown => None,
    }
}
