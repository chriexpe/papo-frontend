//! A notification's words (`docs/design.md` §8, D9 additions), from the
//! SDK's facts about it (`papo_sdk_ui::notification_text`): the title
//! "{author} · #{channel}", or "{author}" for a direct message, with
//! " ({server})" while two or more servers are saved; the body is the reply
//! line's snippet, or "New message" ("Direct message") when the message is
//! not shown.
//!
//! Pure: which facts there are is the SDK's, posting them is `notifier`'s.

use papo_sdk::ResourceSnapshot;
use papo_sdk_ui::{NotificationPlace, NotificationText, Snippet};

use crate::strings;
use crate::timeline::replies::snippet_line;

/// What a notification says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Words {
    pub(crate) title: String,
    pub(crate) body: String,
}

/// The facts the words are made of, borrowed from the SDK's.
pub(crate) struct Facts<'a> {
    pub(crate) sender: Option<&'a str>,
    pub(crate) place: &'a NotificationPlace,
    pub(crate) server: Option<&'a str>,
    pub(crate) body: Option<&'a Snippet>,
}

impl<'a> Facts<'a> {
    pub(crate) fn of(text: &'a NotificationText) -> Facts<'a> {
        Facts {
            sender: text.sender.as_deref(),
            place: &text.place,
            server: text.server.as_deref(),
            body: text.body.as_ref(),
        }
    }
}

/// The words of `facts`, names in the snippet read from `resources`;
/// `several_servers` while two or more servers are saved.
pub(crate) fn words(
    facts: &Facts<'_>,
    resources: &ResourceSnapshot,
    several_servers: bool,
) -> Words {
    let author = facts
        .sender
        .map_or_else(|| strings::someone().to_owned(), str::to_owned);
    let direct = matches!(facts.place, NotificationPlace::Direct);
    let title = match facts.place {
        NotificationPlace::Channel(Some(channel)) => {
            strings::notification_title_channel(&author, channel)
        }
        NotificationPlace::Direct => strings::notification_title_direct(&author),
        // A channel the account has no name for yet: its author alone.
        _ => author,
    };
    let title = match facts.server {
        Some(server) if several_servers => strings::notification_title_server(&title, server),
        _ => title,
    };
    let shown = facts
        .body
        .map(|snippet| snippet_line(snippet, Some(resources)).text)
        .filter(|line| !line.trim().is_empty());
    let body = shown.unwrap_or_else(|| {
        if direct {
            strings::notification_direct_message().to_owned()
        } else {
            strings::notification_new_message().to_owned()
        }
    });
    Words { title, body }
}

#[cfg(test)]
mod tests {
    //! The words of synthetic facts, in English.

    use super::*;

    fn said(place: &NotificationPlace, body: Option<&Snippet>, several_servers: bool) -> Words {
        let facts = Facts {
            sender: Some("Lia"),
            place,
            server: Some("Lumen"),
            body,
        };
        words(
            &facts,
            &ResourceSnapshot::empty(papo_sdk::Generation::FICTIONAL),
            several_servers,
        )
    }

    fn channel() -> NotificationPlace {
        NotificationPlace::Channel(Some("general".to_owned()))
    }

    #[test]
    fn a_channel_message_names_its_author_and_channel_and_the_server_only_among_several() {
        assert_eq!(said(&channel(), None, false).title, "Lia · #general");
        assert_eq!(said(&channel(), None, true).title, "Lia · #general (Lumen)");
    }

    #[test]
    fn without_the_message_the_body_says_only_that_one_came() {
        assert_eq!(said(&channel(), None, false).body, "New message");
        let direct = said(&NotificationPlace::Direct, None, false);
        assert_eq!(
            (direct.title.as_str(), direct.body.as_str()),
            ("Lia", "Direct message")
        );
    }

    #[test]
    fn with_the_message_the_body_is_its_snippet() {
        assert_eq!(said(&channel(), Some(&Snippet::Image), false).body, "Image");
        assert_eq!(
            said(&channel(), Some(&Snippet::Empty), false).body,
            "New message"
        );
    }

    #[test]
    fn an_unknown_sender_is_someone() {
        let unknown = Facts {
            sender: None,
            place: &NotificationPlace::Direct,
            server: None,
            body: None,
        };
        assert_eq!(
            words(
                &unknown,
                &ResourceSnapshot::empty(papo_sdk::Generation::FICTIONAL),
                true
            )
            .title,
            "Someone"
        );
    }

    #[test]
    fn a_direct_message_takes_the_server_too_and_a_nameless_channel_only_its_author() {
        assert_eq!(
            said(&NotificationPlace::Direct, None, true).title,
            "Lia (Lumen)"
        );
        assert_eq!(
            said(&NotificationPlace::Channel(None), None, false).title,
            "Lia"
        );
    }

    #[test]
    fn a_blank_snippet_says_only_that_a_message_came() {
        let blank = Snippet::Link {
            title: Some("  ".to_owned()),
            domain: None,
        };
        assert_eq!(said(&channel(), Some(&blank), false).body, "New message");
    }
}
