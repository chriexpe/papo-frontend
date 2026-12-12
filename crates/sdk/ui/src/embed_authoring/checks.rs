//! The backend's rules for authored custom embeds, checked before sending so an editor can point
//! at the field: limits in Unicode scalars, `#RRGGBB` colours, http(s) links, HTTPS media and
//! picture/video types, and a picture taken from exactly one of the message's files. They follow
//! the pinned backend's `validateCustomEmbeds` and `validateEmbedAttachmentReferences`; the
//! backend stays authoritative. Received embeds and their cards live in `link_preview`.

use papo_sdk::{EmbedInput, EmbedMediaInput};

/// The most custom embeds one message carries.
pub const MAX_EMBEDS: usize = 10;
/// The most fields one embed carries.
pub const MAX_EMBED_FIELDS: usize = 25;
/// The most characters (Unicode scalars) of title, description, author, footer and fields
/// together, over all of a message's embeds.
pub const MAX_EMBED_TEXT_CHARS: usize = 6000;

const TITLE_CHARS: usize = 256;
const DESCRIPTION_CHARS: usize = 4192;
const SITE_NAME_CHARS: usize = 256;
const AUTHOR_NAME_CHARS: usize = 256;
const FOOTER_CHARS: usize = 2048;
const FIELD_NAME_CHARS: usize = 256;
const FIELD_VALUE_CHARS: usize = 1024;
const LINK_CHARS: usize = 2048;
const ATTACHMENT_NAME_CHARS: usize = 128;
const PICTURE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const VIDEO_TYPES: [&str; 3] = ["video/mp4", "video/webm", "video/ogg"];

/// The part of an authored embed an issue is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EmbedInputPart {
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
}

/// What is wrong with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EmbedInputProblem {
    /// Longer than `limit` characters (Unicode scalars).
    TooLong {
        /// The most characters allowed.
        limit: usize,
    },
    /// More than `limit` items.
    TooMany {
        /// The most items allowed.
        limit: usize,
    },
    /// The embed shows nothing.
    Empty,
    /// Not a `#RRGGBB` colour.
    Colour,
    /// Not a link the backend takes (http or https, HTTPS for media, no credentials or port).
    Link,
    /// Not exactly one of the message's files, or a name the backend would change.
    Attachment,
    /// A picture or video type the backend refuses, or a video without one.
    MediaType,
}

/// One broken rule, at the embed (`embed_index`, in the message's order) it was found in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmbedInputIssue {
    /// The embed's position; 0 for rules about the whole list.
    pub embed_index: usize,
    /// The part the rule is about.
    pub part: EmbedInputPart,
    /// The broken rule.
    pub problem: EmbedInputProblem,
}

/// Every rule `inputs` break, in the order an editor shows them; empty when the backend's
/// checks would pass. `attachment_names` are the names the message's files an embed may show
/// are sent with, spoilers left out (admission refuses a spoiler an embed shows): an embed
/// picture taken from a file names exactly one of them.
#[must_use]
pub fn check_custom_embeds(
    inputs: &[EmbedInput],
    attachment_names: &[String],
) -> Vec<EmbedInputIssue> {
    let mut issues = Vec::new();
    if inputs.len() > MAX_EMBEDS {
        issues.push(issue(0, EmbedInputPart::Embeds, too_many(MAX_EMBEDS)));
    }
    let mut total_chars = 0;
    for (index, input) in inputs.iter().enumerate() {
        let mut report = |part, problem| issues.push(issue(index, part, problem));
        check_embed(input, attachment_names, &mut report);
        total_chars += text_chars(input);
    }
    if total_chars > MAX_EMBED_TEXT_CHARS {
        issues.push(issue(
            0,
            EmbedInputPart::TotalText,
            too_long(MAX_EMBED_TEXT_CHARS),
        ));
    }
    issues
}

fn check_embed(
    input: &EmbedInput,
    attachment_names: &[String],
    report: &mut impl FnMut(EmbedInputPart, EmbedInputProblem),
) {
    if !shows_something(input) {
        report(EmbedInputPart::Embed, EmbedInputProblem::Empty);
    }
    let author = input.author.as_ref();
    for (part, value, limit) in [
        (EmbedInputPart::Title, input.title.as_deref(), TITLE_CHARS),
        (
            EmbedInputPart::Description,
            input.description.as_deref(),
            DESCRIPTION_CHARS,
        ),
        (
            EmbedInputPart::SiteName,
            input.site_name.as_deref(),
            SITE_NAME_CHARS,
        ),
        (
            EmbedInputPart::Author,
            author.and_then(|author| author.name.as_deref()),
            AUTHOR_NAME_CHARS,
        ),
        (
            EmbedInputPart::Footer,
            input
                .footer
                .as_ref()
                .and_then(|footer| footer.text.as_deref()),
            FOOTER_CHARS,
        ),
    ] {
        if chars(value) > limit {
            report(part, too_long(limit));
        }
    }
    if let Some(colour) = filled(input.color.as_deref())
        && !is_colour(colour)
    {
        report(EmbedInputPart::Colour, EmbedInputProblem::Colour);
    }
    for (part, value, https) in [
        (EmbedInputPart::Link, input.url.as_deref(), false),
        (
            EmbedInputPart::AuthorLink,
            author.and_then(|author| author.url.as_deref()),
            false,
        ),
        (
            EmbedInputPart::AuthorIcon,
            author.and_then(|author| author.icon_url.as_deref()),
            true,
        ),
    ] {
        if let Some(value) = filled(value)
            && !is_link(value, https)
        {
            report(part, EmbedInputProblem::Link);
        }
    }
    for (part, media) in [
        (EmbedInputPart::Thumbnail, input.thumbnail.as_ref()),
        (EmbedInputPart::Image, input.image.as_ref()),
    ] {
        if let Some(media) = media {
            check_picture(media, attachment_names, &mut |problem| {
                report(part, problem);
            });
        }
    }
    if let Some(video) = input.video.as_ref() {
        check_video(video, &mut |problem| report(EmbedInputPart::Video, problem));
    }
    let fields = input.fields.as_deref().unwrap_or_default();
    if fields.len() > MAX_EMBED_FIELDS {
        report(EmbedInputPart::Fields, too_many(MAX_EMBED_FIELDS));
    }
    for field in fields {
        if chars(Some(field.name.as_str())) > FIELD_NAME_CHARS {
            report(EmbedInputPart::FieldName, too_long(FIELD_NAME_CHARS));
        }
        if chars(Some(field.value.as_str())) > FIELD_VALUE_CHARS {
            report(EmbedInputPart::FieldValue, too_long(FIELD_VALUE_CHARS));
        }
    }
}

/// A thumbnail or main picture: a file of the message, or an HTTPS link; a known picture type.
fn check_picture(
    media: &EmbedMediaInput,
    attachment_names: &[String],
    report: &mut impl FnMut(EmbedInputProblem),
) {
    let kind = media_type(media.mime_type.as_deref());
    if !kind.is_empty() && !PICTURE_TYPES.contains(&kind.as_str()) {
        report(EmbedInputProblem::MediaType);
    }
    match filled(media.attachment_name.as_deref()) {
        Some(name) => {
            let named = attachment_names.iter().filter(|held| *held == name).count();
            if filled(media.url.as_deref()).is_some() || !is_sent_name(name) || named != 1 {
                report(EmbedInputProblem::Attachment);
            }
        }
        None => {
            if !filled(media.url.as_deref()).is_some_and(|url| is_link(url, true)) {
                report(EmbedInputProblem::Link);
            }
        }
    }
}

/// A video: an HTTPS link to a file of a known video type (never a message's file).
fn check_video(media: &EmbedMediaInput, report: &mut impl FnMut(EmbedInputProblem)) {
    if filled(media.attachment_name.as_deref()).is_some() {
        report(EmbedInputProblem::Attachment);
    }
    match filled(media.url.as_deref()) {
        Some(url) if is_link(url, true) => {
            if !is_public_video(url, media.mime_type.as_deref()) {
                report(EmbedInputProblem::MediaType);
            }
        }
        _ => report(EmbedInputProblem::Link),
    }
}

/// A video the backend takes from its link: HTTPS, at most 2048 characters, a known type.
pub(super) fn is_public_video(url: &str, mime_type: Option<&str>) -> bool {
    is_link(url, true) && VIDEO_TYPES.contains(&media_type(mime_type).as_str())
}

fn shows_something(input: &EmbedInput) -> bool {
    let author = input.author.as_ref();
    [
        input.title.as_deref(),
        input.description.as_deref(),
        input.url.as_deref(),
        input.site_name.as_deref(),
        author.and_then(|author| author.name.as_deref()),
        author.and_then(|author| author.icon_url.as_deref()),
        input
            .footer
            .as_ref()
            .and_then(|footer| footer.text.as_deref()),
    ]
    .into_iter()
    .any(|value| filled(value).is_some())
        || input.thumbnail.is_some()
        || input.image.is_some()
        || input.video.is_some()
        || input
            .fields
            .as_ref()
            .is_some_and(|fields| !fields.is_empty())
}

/// The characters that count toward [`MAX_EMBED_TEXT_CHARS`].
fn text_chars(input: &EmbedInput) -> usize {
    chars(input.title.as_deref())
        + chars(input.description.as_deref())
        + chars(
            input
                .author
                .as_ref()
                .and_then(|author| author.name.as_deref()),
        )
        + chars(
            input
                .footer
                .as_ref()
                .and_then(|footer| footer.text.as_deref()),
        )
        + input
            .fields
            .iter()
            .flatten()
            .map(|field| chars(Some(field.name.as_str())) + chars(Some(field.value.as_str())))
            .sum::<usize>()
}

fn chars(value: Option<&str>) -> usize {
    value.map_or(0, |value| value.chars().count())
}

fn filled(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.trim().is_empty())
}

fn is_colour(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// An http(s) link with a host, no credentials and the scheme's own port, at most 2048
/// characters; `https` asks for HTTPS (media the backend fetches).
fn is_link(value: &str, https: bool) -> bool {
    if value.chars().count() > LINK_CHARS {
        return false;
    }
    let Ok(url) = url::Url::parse(value.trim()) else {
        return false;
    };
    let scheme_ok = if https {
        url.scheme() == "https"
    } else {
        matches!(url.scheme(), "http" | "https")
    };
    scheme_ok
        && url.host_str().is_some_and(|host| !host.is_empty())
        && url.username().is_empty()
        && url.password().is_none()
        // `Url` drops the scheme's default port, so any port left is another one.
        && url.port().is_none()
}

/// A file name the backend keeps as it is: no folder, no control character, no surrounding
/// space, at most 128 characters.
fn is_sent_name(name: &str) -> bool {
    name.trim() == name
        && name.chars().count() <= ATTACHMENT_NAME_CHARS
        && !name
            .chars()
            .any(|character| character.is_control() || matches!(character, '/' | '\\'))
}

/// A media type without its parameters, lowercase; empty when none was given.
fn media_type(value: Option<&str>) -> String {
    value
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

const fn issue(
    embed_index: usize,
    part: EmbedInputPart,
    problem: EmbedInputProblem,
) -> EmbedInputIssue {
    EmbedInputIssue {
        embed_index,
        part,
        problem,
    }
}

const fn too_long(limit: usize) -> EmbedInputProblem {
    EmbedInputProblem::TooLong { limit }
}

const fn too_many(limit: usize) -> EmbedInputProblem {
    EmbedInputProblem::TooMany { limit }
}
