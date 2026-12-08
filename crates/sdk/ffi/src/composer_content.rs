//! Shared mention, Markdown and delimiter helpers using native UTF-16 coordinates.
use crate::{
    content::FfiMentionTarget,
    error::FfiError,
    identity::parse_uuid,
    session::FfiSession,
    text_range::{FfiTextRange, byte_caret},
};
use papo_sdk_ui::{self as ui, message_content as content};
use std::sync::{Arc, Mutex};

/// A concrete mention binding over native UTF-16 text coordinates.
#[derive(Clone, uniffi::Record)]
pub struct FfiComposerMention {
    /// Bound backend person UUID, never a display-name lookup.
    pub user_id: String,
    /// UTF-16 half-open range occupied by this binding.
    pub range: FfiTextRange,
    /// Exact bound display text used to reject stale text edits.
    pub text: String,
}
impl FfiComposerMention {
    pub(crate) fn binding(&self, text: &str) -> Result<content::ComposerMentionBinding, FfiError> {
        let byte_range = self.range.bytes(text)?;
        let start = usize::try_from(self.range.start).map_err(|_| FfiError::InvalidInput)?;
        let end = usize::try_from(self.range.end).map_err(|_| FfiError::InvalidInput)?;
        Ok(content::ComposerMentionBinding {
            id: parse_uuid(&self.user_id)?,
            byte_range,
            utf16_range: start..end,
            text: self.text.clone(),
        })
    }
}
impl From<content::ComposerMentionBinding> for FfiComposerMention {
    fn from(value: content::ComposerMentionBinding) -> Self {
        Self {
            user_id: value.id.to_string(),
            range: FfiTextRange {
                start: value.utf16_range.start as u64,
                end: value.utf16_range.end as u64,
            },
            text: value.text,
        }
    }
}
/// Editable display text plus stable mention bindings decoded by the shared parser.
#[derive(Clone, uniffi::Record)]
pub struct FfiDecodedMentions {
    /// Native editor display text.
    pub text: String,
    /// Canonical person bindings with UTF-16 ranges.
    pub bindings: Vec<FfiComposerMention>,
}
/// Shared composer styling category.
#[derive(Clone, uniffi::Enum)]
pub enum FfiPreviewKind {
    /// Markdown heading syntax.
    Heading {
        /// Heading depth admitted by the shared parser.
        level: u8,
    },
    /// Strong-emphasis syntax.
    Bold,
    /// Emphasis syntax.
    Italic,
    /// Struck-through text syntax.
    Strikethrough,
    /// Inline code syntax.
    Code,
    /// Fenced or indented code-block syntax.
    CodeBlock,
    /// Spoiler-delimited text syntax.
    Spoiler,
    /// Markdown link syntax.
    Link,
    /// Block-quotation syntax.
    BlockQuote,
    /// A bound person mention or shared everyone token.
    Mention {
        /// Stable mention identity, independent of its display text.
        target: FfiMentionTarget,
    },
}
impl From<content::PreviewSpanKind> for FfiPreviewKind {
    fn from(value: content::PreviewSpanKind) -> Self {
        match value {
            content::PreviewSpanKind::Heading(level) => Self::Heading { level },
            content::PreviewSpanKind::Bold => Self::Bold,
            content::PreviewSpanKind::Italic => Self::Italic,
            content::PreviewSpanKind::Strikethrough => Self::Strikethrough,
            content::PreviewSpanKind::Code => Self::Code,
            content::PreviewSpanKind::CodeBlock => Self::CodeBlock,
            content::PreviewSpanKind::Spoiler => Self::Spoiler,
            content::PreviewSpanKind::Link => Self::Link,
            content::PreviewSpanKind::BlockQuote => Self::BlockQuote,
            content::PreviewSpanKind::Mention(target) => Self::Mention {
                target: target.into(),
            },
        }
    }
}
/// One shared composer styling span over UTF-16 text coordinates.
#[derive(Clone, uniffi::Record)]
pub struct FfiPreviewSpan {
    /// Shared Markdown or mention presentation category.
    pub kind: FfiPreviewKind,
    /// UTF-16 half-open span.
    pub range: FfiTextRange,
}
/// A shared caret completion range and current typed query.
#[derive(Clone, uniffi::Record)]
pub struct FfiComposerQuery {
    /// UTF-16 half-open range to replace when a suggestion is accepted.
    pub range: FfiTextRange,
    /// Query text without reconstructing punctuation rules natively.
    pub text: String,
}
/// One coherent composer pass for formatting and both completion modes.
#[derive(Clone, uniffi::Record)]
pub struct FfiComposerAnalysis {
    /// Shared Markdown/mention styling spans.
    pub preview: Vec<FfiPreviewSpan>,
    /// Current eligible mention query, when any.
    pub mention: Option<FfiComposerQuery>,
    /// Current eligible shortcode query, when any.
    pub emoji: Option<FfiComposerQuery>,
}
/// One coherent shared pass for composer highlighting and completion boundaries.
///
/// # Errors
/// Returns `FfiError::InvalidInput` for malformed mention UUIDs or UTF-16
/// caret/binding ranges that do not fit the exact source text.
#[uniffi::export]
pub fn analyze_composer(
    text: &str,
    caret_utf16: u64,
    bindings: &[FfiComposerMention],
) -> Result<FfiComposerAnalysis, FfiError> {
    let caret = byte_caret(text, caret_utf16)?;
    let bindings: Vec<_> = bindings
        .iter()
        .map(|value| value.binding(text))
        .collect::<Result<_, _>>()?;
    let pills: Vec<_> = bindings
        .iter()
        .map(|value| value.byte_range.clone())
        .collect();
    let preview = content::preview_spans_with_bindings(text, &bindings)
        .into_iter()
        .map(|value| FfiPreviewSpan {
            kind: value.kind.into(),
            range: FfiTextRange {
                start: value.utf16_range.start as u64,
                end: value.utf16_range.end as u64,
            },
        })
        .collect();
    Ok(FfiComposerAnalysis {
        preview,
        mention: ui::mention_query(text, caret, &pills).map(|value| FfiComposerQuery {
            range: FfiTextRange::from_bytes(text, &value.byte_range),
            text: value.text,
        }),
        emoji: ui::emoji_query(text, caret, &pills).map(|value| FfiComposerQuery {
            range: FfiTextRange::from_bytes(text, &value.byte_range),
            text: value.text,
        }),
    })
}
#[uniffi::export]
/// Encodes validated native mention bindings with canonical backend person identities.
///
/// # Errors
/// Returns `FfiError::InvalidInput` for malformed person UUIDs or binding ranges
/// that cannot be represented in the exact source text.
pub fn encode_composer_mentions(
    text: &str,
    bindings: &[FfiComposerMention],
) -> Result<String, FfiError> {
    let bindings: Vec<_> = bindings
        .iter()
        .map(|value| value.binding(text))
        .collect::<Result<_, _>>()?;
    Ok(content::encode_composer_mentions(text, &bindings))
}
/// A shared channel-eligible mention candidate.
#[derive(Clone, uniffi::Record)]
pub struct FfiMentionSuggestion {
    /// Canonical person or everyone target.
    pub target: FfiMentionTarget,
    /// Shared resolved display label.
    pub name: String,
    /// Confirmed username for disambiguation, when available.
    pub username: Option<String>,
}
#[uniffi::export]
impl FfiSession {
    /// Decodes wire mentions for editing with current shared display names and stable bindings.
    ///
    /// # Errors
    /// Returns `FfiError::Closed` if the captured account session has been revoked.
    pub fn decode_composer_mentions(&self, wire: &str) -> Result<FfiDecodedMentions, FfiError> {
        if self.inner.is_closed() {
            return Err(FfiError::Closed);
        }
        let source = self.inner.subscribe_resources();
        let image = Arc::clone(&source.borrow());
        let value = content::decode_composer_mentions(wire, |id| {
            image.users.get(id).and_then(|user| {
                ui::display_name(user.nickname.as_deref(), user.username.as_deref())
            })
        });
        Ok(FfiDecodedMentions {
            text: value.text,
            bindings: value.bindings.into_iter().map(Into::into).collect(),
        })
    }
    /// Computes shared channel-eligible mention candidates without loading profiles.
    ///
    /// # Errors
    /// Returns `FfiError::Closed` for a revoked session or `FfiError::InvalidInput`
    /// if the channel identifier is not a UUID.
    pub fn mention_suggestions(
        &self,
        channel_id: &str,
        query: &str,
    ) -> Result<Vec<FfiMentionSuggestion>, FfiError> {
        if self.inner.is_closed() {
            return Err(FfiError::Closed);
        }
        let source = self.inner.subscribe_resources();
        let image = Arc::clone(&source.borrow());
        Ok(ui::mention_suggestions(
            &image,
            self.inner.account().user(),
            parse_uuid(channel_id)?,
            query,
        )
        .into_iter()
        .map(|value| FfiMentionSuggestion {
            target: value.target.into(),
            name: value.name,
            username: value.username,
        })
        .collect())
    }
}
/// Shared Markdown formatting command over the native selection.
#[derive(Clone, uniffi::Enum)]
pub enum FfiSelectionFormat {
    /// Toggle shared strong-emphasis delimiters.
    Bold,
    /// Toggle shared emphasis delimiters.
    Italic,
    /// Toggle shared strikethrough delimiters.
    Strikethrough,
    /// Toggle shared inline-code delimiters.
    Code,
    /// Toggle shared spoiler delimiters.
    Spoiler,
    /// Format the selection as a Markdown link.
    Link {
        /// Destination text; absence uses the shared editable link placeholder.
        url: Option<String>,
    },
}
impl From<FfiSelectionFormat> for content::SelectionFormat {
    fn from(value: FfiSelectionFormat) -> Self {
        match value {
            FfiSelectionFormat::Bold => Self::Bold,
            FfiSelectionFormat::Italic => Self::Italic,
            FfiSelectionFormat::Strikethrough => Self::Strikethrough,
            FfiSelectionFormat::Code => Self::Code,
            FfiSelectionFormat::Spoiler => Self::Spoiler,
            FfiSelectionFormat::Link { url } => Self::Link { url },
        }
    }
}
/// Text and selection after a shared formatting command.
#[derive(Clone, uniffi::Record)]
pub struct FfiSelectionEdit {
    /// Complete resulting editor text.
    pub text: String,
    /// Resulting UTF-16 half-open selection.
    pub selection: FfiTextRange,
}
#[uniffi::export]
/// Applies the shared Markdown command and returns its resulting native UTF-16 selection.
///
/// # Errors
/// Returns `FfiError::InvalidInput` if the selection does not fit the source text
/// or the shared formatting command rejects its range.
pub fn format_selection(
    text: &str,
    selection: FfiTextRange,
    format: FfiSelectionFormat,
) -> Result<FfiSelectionEdit, FfiError> {
    let range = selection.bytes(text)?;
    let value = content::apply_selection_format(text, range, &format.into())
        .map_err(|_| FfiError::InvalidInput)?;
    Ok(FfiSelectionEdit {
        text: value.text,
        selection: FfiTextRange {
            start: value.utf16_selection.start as u64,
            end: value.utf16_selection.end as u64,
        },
    })
}
/// Native origin of a text edit, preserving IME and paste distinctions.
#[derive(Clone, uniffi::Enum)]
pub enum FfiTextChangeSource {
    /// Direct keyboard typing, eligible for shared pair insertion.
    Typing,
    /// Native paste; do not reinterpret it as typed punctuation.
    Paste,
    /// Native input-method commit, retaining the shared IME policy.
    ImeCommit,
    /// A programmatic text replacement.
    Programmatic,
}
impl From<FfiTextChangeSource> for content::TextChangeSource {
    fn from(value: FfiTextChangeSource) -> Self {
        match value {
            FfiTextChangeSource::Typing => Self::Typing,
            FfiTextChangeSource::Paste => Self::Paste,
            FfiTextChangeSource::ImeCommit => Self::ImeCommit,
            FfiTextChangeSource::Programmatic => Self::Programmatic,
        }
    }
}
/// Text and caret produced by the shared delimiter-pair state.
#[derive(Clone, uniffi::Record)]
pub struct FfiPairEdit {
    /// Complete resulting editor text.
    pub text: String,
    /// Resulting caret as a UTF-16 code-unit offset.
    pub caret_utf16: u64,
}
impl From<content::PairEdit> for FfiPairEdit {
    fn from(value: content::PairEdit) -> Self {
        Self {
            text: value.text,
            caret_utf16: value.utf16_caret as u64,
        }
    }
}
/// One editor's SDK delimiter state, independent of native IME/focus/undo ownership.
#[derive(uniffi::Object)]
pub struct FfiPairClosing {
    inner: Mutex<Option<content::PairClosing>>,
}
#[uniffi::export]
impl FfiPairClosing {
    #[uniffi::constructor]
    /// Creates an independent owner for this shared helper.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(None),
        })
    }
    /// Applies one native editor change to the shared delimiter-pair state.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the UTF-16 caret does not fit the new text.
    pub fn change(
        &self,
        previous: &str,
        text: &str,
        caret_utf16: u64,
        source: FfiTextChangeSource,
    ) -> Result<Option<FfiPairEdit>, FfiError> {
        let caret = byte_caret(text, caret_utf16)?;
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(
            content::on_pair_change(previous, text, caret, source.into(), &mut inner)
                .map(Into::into),
        )
    }
    /// Uses the shared remembered delimiter state to step across an eligible closing character.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the UTF-16 caret does not fit the source text.
    pub fn skip_closer(
        &self,
        text: &str,
        caret_utf16: u64,
    ) -> Result<Option<FfiPairEdit>, FfiError> {
        let caret = byte_caret(text, caret_utf16)?;
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(content::skip_pair_closer(text, caret, &mut inner).map(Into::into))
    }
    /// Forgets this editor's remembered shared delimiter pair.
    pub fn reset(&self) {
        *self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}
#[uniffi::export]
/// Normalizes fenced blocks with the SDK parser's canonical formatting rule.
#[must_use]
pub fn normalize_fenced_code_blocks(text: &str) -> String {
    content::normalize_fenced_code_blocks(text)
}
#[uniffi::export]
/// Checks the shared Markdown link policy before a native link action.
#[must_use]
pub fn safe_message_link(href: &str) -> bool {
    content::is_safe_href(href)
}
