//! Which representation of an attachment's still picture a client fetches for a box (the SDK's
//! media read policy): the server's thumbnail first whenever it made one, whether or not the wire
//! states its size, and the original only once the thumbnail turns out smaller than the box.
//! Owns only the rule; fetching (`MediaService`), decoding and drawing are the client's.

use papo_sdk::Attachment;

/// Whether `attachment`'s still picture starts from the server's thumbnail: whenever it has one.
#[must_use]
pub fn starts_from_thumbnail(attachment: &Attachment) -> bool {
    attachment
        .thumbnail_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty())
}

/// Whether the original is still needed once the thumbnail's longer side is known
/// (`thumbnail_long_px`, from the wire or from decoding it), for a box whose longer side is
/// `box_px` device pixels: when the thumbnail is smaller than the box.
#[must_use]
pub fn needs_original(thumbnail_long_px: u32, box_px: f32) -> bool {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a thumbnail's side, up to a few thousand"
    )]
    let thumbnail_px = thumbnail_long_px as f32;
    thumbnail_px < box_px
}

#[cfg(test)]
mod tests {
    use super::{needs_original, starts_from_thumbnail};
    use papo_sdk::Attachment;

    #[test]
    fn a_thumbnail_is_the_first_step_whenever_the_server_made_one() {
        let mut photo = Attachment {
            thumbnail_id: Some("d29b067a-163c-4714-b8ab-79d0f3359b24".into()),
            ..Attachment::default()
        };
        assert!(
            starts_from_thumbnail(&photo),
            "with no size on the wire too"
        );
        photo.thumbnail_id = Some(String::new());
        assert!(!starts_from_thumbnail(&photo));
        photo.thumbnail_id = None;
        assert!(!starts_from_thumbnail(&photo));
    }

    #[test]
    fn the_original_follows_only_when_the_thumbnail_is_smaller_than_the_box() {
        assert!(needs_original(512, 896.0));
        assert!(!needs_original(1024, 896.0));
        assert!(!needs_original(896, 896.0));
    }
}
