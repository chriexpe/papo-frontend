//! An audit event as a sentence (`docs/design.md` §8, Audit log): the template its deed names,
//! with its slots filled as pieces: people in bold (pressing one filters by them), channels in
//! the link colour (pressing one filters by it), names of roles, emoji and webhooks in bold.
//!
//! Owns the choice of template and the pieces; the words are the catalog's
//! (`strings/server_audit.rs`), the drawing `settings/audit_view.rs`'.

use papo_sdk::Uuid;
use papo_sdk_ui::{AccountPart, AuditDeed, AuditEvent, Change};

use crate::strings;

/// A piece of a sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    Text(String),
    /// A person, by the name the server shows; pressing it puts `filter` in the person search.
    Person {
        name: String,
        filter: String,
    },
    /// A channel; pressing it filters by it when it has an id.
    Channel {
        name: String,
        id: Option<Uuid>,
    },
    /// A role, emoji, webhook or file name.
    Name(String),
}

/// What a sentence names people, channels and roles by: the account's resources now.
pub(crate) struct Names<'a> {
    /// A member's shown name and username, by id.
    pub(crate) person: &'a dyn Fn(Uuid) -> Option<(String, String)>,
    /// A member's shown name, by username.
    pub(crate) by_username: &'a dyn Fn(&str) -> Option<String>,
    pub(crate) channel: &'a dyn Fn(Uuid) -> Option<String>,
    pub(crate) role: &'a dyn Fn(Uuid) -> Option<String>,
}

/// `event` as pieces of a sentence.
pub(crate) fn sentence(event: &AuditEvent, names: &Names<'_>) -> Vec<Piece> {
    let (template, name) = template(&event.deed);
    let slots = Slots { event, names, name };
    fill(template, &slots)
}

/// What fills a template's slots.
struct Slots<'a> {
    event: &'a AuditEvent,
    names: &'a Names<'a>,
    /// What `{{name}}`, `{{role}}` or `{{file}}` name when the deed carries it.
    name: Option<String>,
}

impl Slots<'_> {
    fn piece(&self, slot: &str) -> Piece {
        match slot {
            "actor" => self.actor(),
            "target" => self.target(),
            "channel" => self.channel(),
            "role" => self.role(),
            "file" => self.name.clone().map_or_else(
                || Piece::Text(strings::server_audit_a_file().to_owned()),
                Piece::Name,
            ),
            _ => self.name.clone().map_or_else(
                || Piece::Text(strings::server_audit_something().to_owned()),
                Piece::Name,
            ),
        }
    }

    fn actor(&self) -> Piece {
        let Some(username) = &self.event.actor else {
            return Piece::Text(strings::server_audit_someone().to_owned());
        };
        Piece::Person {
            name: (self.names.by_username)(username).unwrap_or_else(|| username.clone()),
            filter: format!("@{username}"),
        }
    }

    fn target(&self) -> Piece {
        let someone = || Piece::Text(strings::server_audit_someone_else().to_owned());
        let Some(id) = self.event.target else {
            return someone();
        };
        match (self.names.person)(id) {
            Some((name, username)) => Piece::Person {
                name,
                filter: format!("@{username}"),
            },
            // Not a member any more: its id is all there is, and the search takes its start.
            None => Piece::Person {
                name: strings::server_audit_someone_else().to_owned(),
                filter: id.to_string(),
            },
        }
    }

    fn channel(&self) -> Piece {
        let id = self.event.channel;
        let known = id.and_then(|id| (self.names.channel)(id));
        // A channel's own deed names it in its metadata (a deleted one has no id to look up).
        let named = known.or_else(|| {
            matches!(
                self.event.deed,
                AuditDeed::Channel { .. } | AuditDeed::ChannelMoved { .. }
            )
            .then(|| self.name.clone())
            .flatten()
        });
        match named {
            Some(name) => Piece::Channel {
                name: format!("#{name}"),
                id,
            },
            None => Piece::Text(strings::server_audit_a_channel().to_owned()),
        }
    }

    fn role(&self) -> Piece {
        let by_id = match &self.event.deed {
            AuditDeed::RoleMember { role, .. } | AuditDeed::ChannelAccess { role, .. } => {
                role.and_then(|role| (self.names.role)(role))
            }
            _ => None,
        };
        by_id.or_else(|| self.name.clone()).map_or_else(
            || Piece::Text(strings::server_audit_a_role().to_owned()),
            Piece::Name,
        )
    }
}

/// The template `deed` reads as, and the name its `{{name}}`, `{{role}}` or `{{file}}` slot
/// takes from it.
fn template(deed: &AuditDeed) -> (&'static str, Option<String>) {
    match deed {
        AuditDeed::Message { change, by_webhook } => (message(*change, *by_webhook), None),
        AuditDeed::Pin { pinned: true } => (strings::audit_pinned(), None),
        AuditDeed::Pin { pinned: false } => (strings::audit_unpinned(), None),
        AuditDeed::MessageBlocked => (strings::audit_blocked(), None),
        AuditDeed::Upload { filename } => (strings::audit_uploaded(), filename.clone()),
        AuditDeed::Channel { change, name } => {
            let template = match change {
                Change::Created => strings::audit_channel_created(),
                Change::Updated => strings::audit_channel_updated(),
                Change::Deleted => strings::audit_channel_deleted(),
            };
            (template, name.clone())
        }
        AuditDeed::ChannelMoved { name } => (strings::audit_channel_moved(), name.clone()),
        AuditDeed::ChannelAccess { removed: false, .. } => (strings::audit_access_given(), None),
        AuditDeed::ChannelAccess { removed: true, .. } => (strings::audit_access_removed(), None),
        AuditDeed::Role { change, name } => {
            let template = match change {
                Change::Created => strings::audit_role_created(),
                Change::Updated => strings::audit_role_updated(),
                Change::Deleted => strings::audit_role_deleted(),
            };
            (template, name.clone())
        }
        AuditDeed::RoleMember { given: true, .. } => (strings::audit_role_given(), None),
        AuditDeed::RoleMember { given: false, .. } => (strings::audit_role_taken(), None),
        AuditDeed::Ban { banned: true } => (strings::audit_banned(), None),
        AuditDeed::Ban { banned: false } => (strings::audit_unbanned(), None),
        AuditDeed::PasswordReset => (strings::audit_password_reset(), None),
        AuditDeed::PasswordChanged => (strings::audit_password_changed(), None),
        AuditDeed::Registered => (strings::audit_registered(), None),
        AuditDeed::OwnAccount(part) => (own(*part), None),
        AuditDeed::ConnectionsDropped { all: true } => (strings::audit_connections_all(), None),
        AuditDeed::ConnectionsDropped { all: false } => (strings::audit_connection_one(), None),
        AuditDeed::Emoji { added: true, name } => {
            (strings::audit_emoji_added(), name.as_deref().map(colons))
        }
        AuditDeed::Emoji {
            added: false,
            name: Some(name),
        } => (strings::audit_emoji_deleted(), Some(colons(name))),
        AuditDeed::Emoji {
            added: false,
            name: None,
        } => (strings::audit_emoji_deleted_unnamed(), None),
        AuditDeed::Server {
            created: true,
            name,
        } => (strings::audit_server_created(), name.clone()),
        AuditDeed::Server { created: false, .. } => (strings::audit_server_updated(), None),
        AuditDeed::Webhook { change, name } => {
            let template = match change {
                Change::Created => strings::audit_webhook_made(),
                Change::Updated => strings::audit_webhook_changed(),
                Change::Deleted => strings::audit_webhook_revoked(),
            };
            (template, name.clone())
        }
        AuditDeed::Unknown(code) => (strings::audit_unknown(), Some(code.clone())),
        // A deed a later SDK adds: its family's icon still shows; the words say who acted.
        _ => (strings::audit_unknown(), None),
    }
}

fn message(change: Change, by_webhook: bool) -> &'static str {
    match (change, by_webhook) {
        (Change::Created, false) => strings::audit_message_sent(),
        (Change::Updated, false) => strings::audit_message_edited(),
        (Change::Deleted, false) => strings::audit_message_deleted(),
        (Change::Created, true) => strings::audit_webhook_sent(),
        (Change::Updated, true) => strings::audit_webhook_edited(),
        (Change::Deleted, true) => strings::audit_webhook_deleted(),
    }
}

fn own(part: AccountPart) -> &'static str {
    match part {
        AccountPart::Profile => strings::audit_own_profile(),
        AccountPart::Photo => strings::audit_own_photo(),
        AccountPart::Banner => strings::audit_own_banner(),
        AccountPart::Status => strings::audit_own_status(),
        AccountPart::Settings => strings::audit_own_settings(),
    }
}

/// An emoji's name as it is written.
fn colons(name: &str) -> String {
    format!(":{name}:")
}

/// `template` with each `{{slot}}` replaced by its piece and the words around it as text.
fn fill(template: &str, slots: &Slots<'_>) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        let Some(close) = rest[open..].find("}}").map(|close| open + close) else {
            break;
        };
        if open > 0 {
            pieces.push(Piece::Text(rest[..open].to_owned()));
        }
        pieces.push(slots.piece(&rest[open + 2..close]));
        rest = &rest[close + 2..];
    }
    if !rest.is_empty() {
        pieces.push(Piece::Text(rest.to_owned()));
    }
    pieces
}

#[cfg(test)]
mod tests {
    use papo_sdk::Uuid;
    use papo_sdk_ui::{AuditDeed, AuditEvent, Change};

    use super::{Names, Piece, sentence};

    fn event(deed: AuditDeed, target: Option<Uuid>, channel: Option<Uuid>) -> AuditEvent {
        AuditEvent {
            id: None,
            at_us: None,
            actor: Some("tomas".into()),
            target,
            channel,
            deed,
            family: None,
            removes: false,
        }
    }

    fn names<T>(test: impl FnOnce(&Names<'_>) -> T) -> T {
        let person = |id: Uuid| (id == Uuid::from_u128(4)).then(|| ("Rafa".into(), "rafa".into()));
        let by_username = |name: &str| (name == "tomas").then(|| "Tomás".to_owned());
        let channel = |id: Uuid| (id == Uuid::from_u128(7)).then(|| "general".to_owned());
        let role = |id: Uuid| (id == Uuid::from_u128(3)).then(|| "Mods".to_owned());
        test(&Names {
            person: &person,
            by_username: &by_username,
            channel: &channel,
            role: &role,
        })
    }

    #[test]
    fn people_and_channels_become_pieces_between_the_words() {
        let deleted = event(
            AuditDeed::Message {
                change: Change::Deleted,
                by_webhook: false,
            },
            None,
            Some(Uuid::from_u128(7)),
        );
        let pieces = names(|names| sentence(&deleted, names));
        assert_eq!(
            pieces,
            vec![
                Piece::Person {
                    name: "Tomás".into(),
                    filter: "@tomas".into()
                },
                Piece::Text(" deleted a message in ".into()),
                Piece::Channel {
                    name: "#general".into(),
                    id: Some(Uuid::from_u128(7))
                },
            ]
        );
    }

    #[test]
    fn a_role_given_names_the_role_and_the_person() {
        let given = event(
            AuditDeed::RoleMember {
                role: Some(Uuid::from_u128(3)),
                given: true,
            },
            Some(Uuid::from_u128(4)),
            None,
        );
        let pieces = names(|names| sentence(&given, names));
        assert_eq!(pieces[2], Piece::Name("Mods".into()));
        assert_eq!(
            pieces[4],
            Piece::Person {
                name: "Rafa".into(),
                filter: "@rafa".into()
            }
        );
    }

    #[test]
    fn every_sentence_uses_only_the_slots_it_can_fill() {
        const SLOTS: [&str; 6] = ["actor", "target", "channel", "role", "name", "file"];
        for locale in ["en-US", "pt-BR"] {
            let path = format!("{}/strings/papo/{locale}.json", env!("CARGO_MANIFEST_DIR"));
            let catalog: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(&std::fs::read_to_string(path).expect("the catalog"))
                    .expect("JSON");
            for (key, value) in catalog.iter().filter(|(key, _)| key.starts_with("audit.")) {
                let text = value.as_str().expect("a string");
                for slot in text.split("{{").skip(1) {
                    let name = slot.split("}}").next().unwrap_or_default();
                    assert!(SLOTS.contains(&name), "{locale} {key}: {{{{{name}}}}}");
                }
            }
        }
    }

    #[test]
    fn what_the_backend_did_not_keep_reads_plainly() {
        let gone = event(
            AuditDeed::Channel {
                change: Change::Deleted,
                name: None,
            },
            None,
            None,
        );
        let pieces = names(|names| sentence(&gone, names));
        assert_eq!(pieces.last(), Some(&Piece::Text("a channel".into())));
    }
}
