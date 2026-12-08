//! Whether a received attachment is shown only once the reader asks: the sender sent it as a
//! spoiler, or the server's moderation found it sensitive. Owns only that decision, so every
//! client hides the same attachments; how a hidden one looks and whether the reader revealed
//! it are the client's.

use papo_sdk::Attachment;

use crate::Moderation;

/// Whether `attachment` stays hidden until the reader reveals it. An attachment without a
/// `spoiler` field (from a backend before spoiler attachments) is not a spoiler.
#[must_use]
pub fn hidden_until_revealed(attachment: &Attachment) -> bool {
    attachment.spoiler == Some(true) || Moderation::of(attachment).hides()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attachment(spoiler: Option<bool>, moderation: Option<&str>) -> Attachment {
        Attachment {
            spoiler,
            moderation_status: moderation.map(str::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn a_spoiler_or_a_sensitive_attachment_hides_and_nothing_else_does() {
        assert!(hidden_until_revealed(&attachment(
            Some(true),
            Some("clean")
        )));
        assert!(hidden_until_revealed(&attachment(
            Some(false),
            Some("sensitive")
        )));
        assert!(hidden_until_revealed(&attachment(None, Some("sensitive"))));
        assert!(!hidden_until_revealed(&attachment(
            Some(false),
            Some("clean")
        )));
        assert!(
            !hidden_until_revealed(&attachment(None, None)),
            "an older backend's attachment is shown"
        );
    }
}
