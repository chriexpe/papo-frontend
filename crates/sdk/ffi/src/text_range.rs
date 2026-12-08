//! Checked native UTF-16 ranges translated through the shared Unicode coordinate helpers.
use crate::error::FfiError;
use papo_sdk_ui::message_content as content;

/// Half-open UTF-16 code-unit range used by Android text editors.
#[derive(Clone, Copy, uniffi::Record)]
pub struct FfiTextRange {
    /// Inclusive UTF-16 code-unit offset in the exact source string.
    pub start: u64,
    /// Exclusive UTF-16 code-unit offset in the same source string.
    pub end: u64,
}

impl FfiTextRange {
    pub(crate) fn bytes(&self, text: &str) -> Result<std::ops::Range<usize>, FfiError> {
        let start = usize::try_from(self.start).map_err(|_| FfiError::InvalidInput)?;
        let end = usize::try_from(self.end).map_err(|_| FfiError::InvalidInput)?;
        content::utf16_range_to_utf8(text, &(start..end)).ok_or(FfiError::InvalidInput)
    }
    pub(crate) fn from_bytes(text: &str, bytes: &std::ops::Range<usize>) -> Self {
        // Callers use validated ranges produced by the shared parser for this exact text.
        let range = content::utf8_range_to_utf16(text, bytes).unwrap_or(0..0);
        Self {
            start: range.start as u64,
            end: range.end as u64,
        }
    }
}

pub(crate) fn byte_caret(text: &str, caret: u64) -> Result<usize, FfiError> {
    content::utf16_offset_to_utf8(
        text,
        usize::try_from(caret).map_err(|_| FfiError::InvalidInput)?,
    )
    .ok_or(FfiError::InvalidInput)
}
