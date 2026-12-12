//! Typed translation of the shared checks and preview card for authored custom embeds; the
//! rules themselves live in the SDK UI's `embed_authoring`.

use std::sync::Arc;

use papo_sdk_ui as ui;

use crate::{link_previews::FfiLinkCard, outgoing_embed::FfiEmbedInput};

/// The part of an authored embed an issue is about.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiEmbedInputPart {
    /// The message's list of embeds.
    Embeds,
    /// The embed as a whole.
    Embed,
    /// Title.
    Title,
    /// Description.
    Description,
    /// Site name.
    SiteName,
    /// Colour.
    Colour,
    /// The page the title opens.
    Link,
    /// Author's name.
    Author,
    /// Author's link.
    AuthorLink,
    /// Author's icon.
    AuthorIcon,
    /// Footer text.
    Footer,
    /// Thumbnail.
    Thumbnail,
    /// Main picture.
    Image,
    /// Video.
    Video,
    /// The embed's list of fields.
    Fields,
    /// A field's name.
    FieldName,
    /// A field's value.
    FieldValue,
    /// The text of all the message's embeds together.
    TotalText,
    /// A part newer than this binding.
    Unsupported,
}

/// What is wrong with it.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiEmbedInputProblem {
    /// Longer than `limit` characters (Unicode scalars).
    TooLong {
        /// The most characters allowed.
        limit: u64,
    },
    /// More than `limit` items.
    TooMany {
        /// The most items allowed.
        limit: u64,
    },
    /// The embed shows nothing.
    Empty,
    /// Not a `#RRGGBB` colour.
    Colour,
    /// Not a link the backend takes.
    Link,
    /// Not exactly one of the message's files, or a name the backend would change.
    Attachment,
    /// A picture or video type the backend refuses, or a video without one.
    MediaType,
    /// A rule newer than this binding.
    Unsupported,
}

/// One broken rule, at the embed it was found in.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiEmbedInputIssue {
    /// The embed's position in the message; 0 for rules about the whole list.
    pub embed_index: u64,
    /// The part the rule is about.
    pub part: FfiEmbedInputPart,
    /// The broken rule.
    pub problem: FfiEmbedInputProblem,
}

/// Every backend rule `inputs` break, empty when they would pass; `attachment_names` are the
/// names the message's files are sent with.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned sequences."
)]
pub fn check_custom_embeds(
    inputs: Vec<FfiEmbedInput>,
    attachment_names: Vec<String>,
) -> Vec<FfiEmbedInputIssue> {
    let inputs: Vec<ui::sdk::EmbedInput> = inputs.into_iter().map(Into::into).collect();
    ui::check_custom_embeds(&inputs, &attachment_names)
        .into_iter()
        .map(|issue| FfiEmbedInputIssue {
            embed_index: issue.embed_index as u64,
            part: issue.part.into(),
            problem: issue.problem.into(),
        })
        .collect()
}

/// The card `input` draws as once sent, without media (nothing typed is fetched); `None` when
/// it would show nothing but media.
#[uniffi::export]
#[must_use]
pub fn authored_embed_card(input: FfiEmbedInput) -> Option<Arc<FfiLinkCard>> {
    ui::authored_card(&input.into()).map(|card| Arc::new(FfiLinkCard::new(card)))
}

impl From<ui::EmbedInputPart> for FfiEmbedInputPart {
    fn from(part: ui::EmbedInputPart) -> Self {
        use ui::EmbedInputPart as Part;
        match part {
            Part::Embeds => Self::Embeds,
            Part::Embed => Self::Embed,
            Part::Title => Self::Title,
            Part::Description => Self::Description,
            Part::SiteName => Self::SiteName,
            Part::Colour => Self::Colour,
            Part::Link => Self::Link,
            Part::Author => Self::Author,
            Part::AuthorLink => Self::AuthorLink,
            Part::AuthorIcon => Self::AuthorIcon,
            Part::Footer => Self::Footer,
            Part::Thumbnail => Self::Thumbnail,
            Part::Image => Self::Image,
            Part::Video => Self::Video,
            Part::Fields => Self::Fields,
            Part::FieldName => Self::FieldName,
            Part::FieldValue => Self::FieldValue,
            Part::TotalText => Self::TotalText,
            _ => Self::Unsupported,
        }
    }
}

impl From<ui::EmbedInputProblem> for FfiEmbedInputProblem {
    fn from(problem: ui::EmbedInputProblem) -> Self {
        use ui::EmbedInputProblem as Problem;
        match problem {
            Problem::TooLong { limit } => Self::TooLong {
                limit: limit as u64,
            },
            Problem::TooMany { limit } => Self::TooMany {
                limit: limit as u64,
            },
            Problem::Empty => Self::Empty,
            Problem::Colour => Self::Colour,
            Problem::Link => Self::Link,
            Problem::Attachment => Self::Attachment,
            Problem::MediaType => Self::MediaType,
            _ => Self::Unsupported,
        }
    }
}
