//! Typed parsed content transfer; parsing, token policy and depth bounds belong to SDK UI.

use std::sync::Arc;

use papo_sdk_ui::sdk as sdk;
use papo_sdk_ui::message_content as content;

use crate::{error::FfiError, identity::parse_uuid};

/// Canonical mention target. Names and translated fallback labels belong to the client.
#[derive(Clone, uniffi::Enum)]
pub enum FfiMentionTarget {
    /// A backend person's stable identifier.
    User { user_id: String },
    /// The backend's everyone mention.
    Everyone,
}

impl From<sdk::MentionTarget> for FfiMentionTarget {
    fn from(value: sdk::MentionTarget) -> Self {
        match value {
            sdk::MentionTarget::User(user) => Self::User { user_id: user.to_string() },
            sdk::MentionTarget::Everyone => Self::Everyone,
        }
    }
}

impl TryFrom<FfiMentionTarget> for sdk::MentionTarget {
    type Error = FfiError;

    fn try_from(value: FfiMentionTarget) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiMentionTarget::User { user_id } => Self::User(parse_uuid(&user_id)?),
            FfiMentionTarget::Everyone => Self::Everyone,
        })
    }
}

/// Text styling is structural; fonts, colors and layout remain native client concerns.
#[derive(Clone, uniffi::Record)]
pub struct FfiTextStyle {
    /// Strong emphasis.
    pub bold: bool,
    /// Italic emphasis.
    pub italic: bool,
    /// Strikethrough emphasis.
    pub strikethrough: bool,
}

impl From<content::TextStyle> for FfiTextStyle {
    fn from(value: content::TextStyle) -> Self {
        Self { bold: value.bold, italic: value.italic, strikethrough: value.strikethrough }
    }
}

/// One parsed inline leaf or spoiler container.
#[derive(Clone, uniffi::Enum)]
pub enum FfiInline {
    /// Literal text with cumulative style and a safe optional link.
    Text { text: String, style: FfiTextStyle, link: Option<String> },
    /// Code remains literal and never expands mentions or emoji.
    Code { text: String },
    /// A preserved line break.
    LineBreak,
    /// Spoiler contents; concealment state belongs to the native interaction.
    Spoiler { children: Vec<FfiInline> },
    /// Canonical identity and original token spelling.
    Mention { target: FfiMentionTarget, raw: String, style: FfiTextStyle },
    /// Catalog-resolved emoji identity and original shortcode.
    CustomEmoji { id: String, raw: String },
}

impl From<&content::Inline> for FfiInline {
    fn from(value: &content::Inline) -> Self {
        match value {
            content::Inline::Text { text, style, link, .. } => Self::Text {
                text: text.clone(), style: (*style).into(), link: link.clone(),
            },
            content::Inline::Code(text) => Self::Code { text: text.clone() },
            content::Inline::LineBreak => Self::LineBreak,
            content::Inline::Spoiler(children) => Self::Spoiler {
                children: children.iter().map(Into::into).collect(),
            },
            content::Inline::Mention { target, raw, style } => Self::Mention {
                target: (*target).into(), raw: raw.clone(), style: (*style).into(),
            },
            content::Inline::CustomEmoji { id, raw } => Self::CustomEmoji { id: id.to_string(), raw: raw.clone() },
        }
    }
}

/// Alignment admitted by the shared Markdown parser.
#[derive(Clone, uniffi::Enum)]
pub enum FfiTableAlignment {
    /// Left or unspecified alignment.
    Left,
    /// Center alignment.
    Center,
    /// Right alignment.
    Right,
}

/// One table cell transferred as an ordered set of parsed inline runs.
#[derive(Clone, uniffi::Record)]
pub struct FfiTableCell {
    /// Inline content in source order.
    pub inlines: Vec<FfiInline>,
}

/// One table row.
#[derive(Clone, uniffi::Record)]
pub struct FfiTableRow {
    /// Cells in source order.
    pub cells: Vec<FfiTableCell>,
}

/// One list item, retaining task state independently of its nested blocks.
#[derive(Clone, uniffi::Record)]
pub struct FfiListItem {
    /// Task completion, or absent for an ordinary item.
    pub task: Option<bool>,
    /// Child blocks in source order.
    pub blocks: Vec<FfiBlock>,
}

/// SDK-parsed block tree; clients render it without another Markdown parser.
#[derive(Clone, uniffi::Enum)]
pub enum FfiBlock {
    /// A paragraph.
    Paragraph { inlines: Vec<FfiInline> },
    /// Heading level from one through six.
    Heading { level: u8, inlines: Vec<FfiInline> },
    /// Nested quotation blocks.
    Quote { blocks: Vec<FfiBlock> },
    /// Bullet, ordered or task list; an absent start means bullets.
    List { start: Option<u64>, items: Vec<FfiListItem> },
    /// Literal code with the optional language supplied by the author.
    Code { info: Option<String>, text: String },
    /// A thematic rule.
    Rule,
    /// Table structure and alignment.
    Table { alignments: Vec<FfiTableAlignment>, header: FfiTableRow, rows: Vec<FfiTableRow> },
    /// A preserved extra blank line.
    BlankLine,
}

fn table_row(cells: &[Vec<content::Inline>]) -> FfiTableRow {
    FfiTableRow { cells: cells.iter().map(|inlines| FfiTableCell {
        inlines: inlines.iter().map(Into::into).collect(),
    }).collect() }
}

impl From<&content::Block> for FfiBlock {
    fn from(value: &content::Block) -> Self {
        match value {
            content::Block::Paragraph(inlines) => Self::Paragraph { inlines: inlines.iter().map(Into::into).collect() },
            content::Block::Heading { level, inlines } => Self::Heading { level: *level, inlines: inlines.iter().map(Into::into).collect() },
            content::Block::BlockQuote(blocks) => Self::Quote { blocks: blocks.iter().map(Into::into).collect() },
            content::Block::List { start, items } => Self::List {
                start: *start,
                items: items.iter().map(|item| FfiListItem {
                    task: item.task, blocks: item.blocks.iter().map(Into::into).collect(),
                }).collect(),
            },
            content::Block::CodeBlock { info, text } => Self::Code { info: info.clone(), text: text.clone() },
            content::Block::ThematicBreak => Self::Rule,
            content::Block::Table { alignments, header, rows } => Self::Table {
                alignments: alignments.iter().map(|alignment| match alignment {
                    content::TableAlignment::Left => FfiTableAlignment::Left,
                    content::TableAlignment::Center => FfiTableAlignment::Center,
                    content::TableAlignment::Right => FfiTableAlignment::Right,
                }).collect(),
                header: table_row(header),
                rows: rows.iter().map(|row| table_row(row)).collect(),
            },
            content::Block::BlankLine => Self::BlankLine,
        }
    }
}

/// Shared immutable parsed revision, retaining the SDK's existing parse cache and depth bound.
#[derive(uniffi::Object)]
pub struct FfiContent {
    pub(crate) inner: Arc<content::MessageContent>,
}

impl FfiContent {
    pub(crate) fn from_arc(inner: Arc<content::MessageContent>) -> Arc<Self> {
        Arc::new(Self { inner })
    }
}

#[uniffi::export]
impl FfiContent {
    /// Transfers the complete bounded parsed tree once per rendered message revision.
    pub fn blocks(&self) -> Vec<FfiBlock> {
        self.inner.blocks.iter().map(Into::into).collect()
    }
}

/// Parses a composer preview with the same safe Markdown contract used by SDK timelines.
#[uniffi::export]
pub fn parse_message_content(source: String) -> Arc<FfiContent> {
    FfiContent::from_arc(Arc::new(content::MessageContent::parse(&source)))
}
