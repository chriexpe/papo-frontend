//! Existing desktop administration field admission; native widgets and draft ownership stay local.

/// Maximum server name length, in Unicode scalar values.
pub const SERVER_NAME_MAX_CHARS: usize = 32;
/// Maximum channel or category name length, in Unicode scalar values.
pub const CHANNEL_NAME_MAX_CHARS: usize = 32;
/// Maximum channel topic length, in Unicode scalar values.
pub const CHANNEL_TOPIC_MAX_CHARS: usize = 512;
/// Maximum role name length, in Unicode scalar values.
pub const ROLE_NAME_MAX_CHARS: usize = 32;
/// Maximum stored role colour length, including the leading `#`.
pub const ROLE_COLOUR_MAX_CHARS: usize = 7;
/// Maximum webhook label length, in Unicode scalar values.
pub const WEBHOOK_NAME_MAX_CHARS: usize = 80;
/// Maximum webhook display name length, in Unicode scalar values.
pub const WEBHOOK_DISPLAY_NAME_MAX_CHARS: usize = 100;

/// A field already admitted by desktop's server settings rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdministrationText {
    /// Nonempty server name.
    ServerName,
    /// Nonempty category or channel name.
    ChannelName,
    /// Optional channel topic.
    ChannelTopic,
    /// Nonempty role name.
    RoleName,
    /// Optional role colour, normalized before dispatch.
    RoleColour,
    /// Nonempty webhook label.
    WebhookName,
    /// Optional webhook display name.
    WebhookDisplayName,
}

impl AdministrationText {
    /// Maximum accepted Unicode scalar count after colour normalization.
    #[must_use]
    pub const fn max_chars(self) -> usize {
        match self {
            Self::ServerName => SERVER_NAME_MAX_CHARS,
            Self::ChannelName => CHANNEL_NAME_MAX_CHARS,
            Self::ChannelTopic => CHANNEL_TOPIC_MAX_CHARS,
            Self::RoleName => ROLE_NAME_MAX_CHARS,
            Self::RoleColour => ROLE_COLOUR_MAX_CHARS,
            Self::WebhookName => WEBHOOK_NAME_MAX_CHARS,
            Self::WebhookDisplayName => WEBHOOK_DISPLAY_NAME_MAX_CHARS,
        }
    }

    /// Whether the original field accepts clearing its value.
    #[must_use]
    pub const fn allows_empty(self) -> bool {
        matches!(
            self,
            Self::ChannelTopic | Self::RoleColour | Self::WebhookDisplayName
        )
    }

    /// Existing desktop normalization and length admission. Empty names are kept here so
    /// desktop can preserve its field-close interaction; [`Self::accepts`] refuses their save.
    #[must_use]
    pub fn normalize(self, text: &str) -> Option<String> {
        let text = if self == Self::RoleColour && !text.is_empty() {
            typed_role_colour(text)?
        } else {
            text.to_owned()
        };
        (text.chars().count() <= self.max_chars()).then_some(text)
    }

    /// Whether the field can be submitted, without trimming or inventing a backend value.
    #[must_use]
    pub fn accepts(self, text: &str) -> bool {
        self.submission(text).is_some()
    }

    /// A normalized accepted submission, absent for invalid or disallowed empty input.
    #[must_use]
    pub fn submission(self, text: &str) -> Option<String> {
        self.normalize(text)
            .filter(|text| !text.is_empty() || self.allows_empty())
    }
}

/// Desktop's typed role colour: optional `#`, three digits doubled, six uppercase digits.
#[must_use]
pub fn typed_role_colour(text: &str) -> Option<String> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    let wide: String = match digits.len() {
        3 => digits
            .chars()
            .flat_map(|character| [character, character])
            .collect(),
        6 => digits.to_owned(),
        _ => return None,
    };
    wide.chars()
        .all(|character| character.is_ascii_hexdigit())
        .then(|| format!("#{}", wide.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::{AdministrationText as Field, typed_role_colour};

    #[test]
    fn limits_count_unicode_scalars_and_preserve_optional_empty_values() {
        assert!(Field::ServerName.accepts(&"é".repeat(32)));
        assert!(!Field::ServerName.accepts(&"é".repeat(33)));
        assert!(!Field::ServerName.accepts(""));
        assert!(Field::ChannelTopic.accepts(""));
        assert!(Field::WebhookDisplayName.accepts(""));
        assert!(Field::RoleColour.accepts(""));
    }

    #[test]
    fn the_existing_desktop_colour_admission_is_shared() {
        assert_eq!(typed_role_colour(" #f0a ").as_deref(), Some("#FF00AA"));
        assert_eq!(
            Field::RoleColour.normalize("0090ff").as_deref(),
            Some("#0090FF")
        );
        assert_eq!(typed_role_colour("#éx"), None);
        assert!(!Field::RoleColour.accepts("#GGGGGG"));
    }
}
