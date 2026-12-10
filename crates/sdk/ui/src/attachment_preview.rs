//! Classification of local attachment previews from a bounded header and the displayed filename.
//! This is the existing Desktop preview rule; inspection, cleaning and transport remain in core.

use crate::{AttachmentKind, MAX_PICTURE_BYTES};

/// Leading bytes needed for an ISO media brand following a 64-bit box size.
pub const ATTACHMENT_PREVIEW_HEAD_BYTES: usize = 24;

/// Classifies a local file for drawing, as a received attachment with the same name would draw.
/// Only the first [`ATTACHMENT_PREVIEW_HEAD_BYTES`] bytes are inspected. The size is in bytes;
/// `name` is the displayed, prospective filename. This does not admit media for editing or upload.
#[must_use]
pub fn classify_attachment_preview(head: &[u8], size_bytes: u64, name: &str) -> AttachmentKind {
    let head = &head[..head.len().min(ATTACHMENT_PREVIEW_HEAD_BYTES)];
    match AttachmentKind::from_file(server_label(head), Some(name), Some(size_bytes)) {
        AttachmentKind::Video => return AttachmentKind::Video,
        AttachmentKind::Audio => return AttachmentKind::Audio,
        _ => {}
    }
    if size_bytes > MAX_PICTURE_BYTES {
        return AttachmentKind::File;
    }
    let jpeg = head.starts_with(&[0xFF, 0xD8, 0xFF]);
    let png = head.starts_with(b"\x89PNG\r\n\x1a\n");
    let webp = head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP";
    let gif = head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a");
    if gif {
        AttachmentKind::Gif
    } else if jpeg || png || webp {
        AttachmentKind::Image
    } else {
        AttachmentKind::File
    }
}

/// ISO media brands the server takes for audio (M4A and kin).
const AUDIO_BRANDS: [&[u8; 4]; 4] = [b"M4A ", b"M4B ", b"M4P ", b"F4A "];

/// ISO media brands the server takes for a picture (AVIF, HEIC).
const PICTURE_BRANDS: [&[u8; 4]; 10] = [
    b"avif", b"avis", b"heic", b"heix", b"hevc", b"hevx", b"heim", b"heis", b"mif1", b"msf1",
];

/// The media type the server will give a file starting with `head`, as far as playing it here
/// goes (its `DetectMimeType`): an ISO media file (MP4, MOV, 3GP) is video unless its brand is
/// an audio or picture one, Matroska and `WebM` are video, an AVI is video; an Ogg is
/// `application/ogg`, an MP3 or a WAV audio; the rest is unlabelled here.
fn server_label(head: &[u8]) -> &'static str {
    if head.get(4..8) == Some(b"ftyp") {
        let Some(size) = head
            .get(..4)
            .and_then(|size| <[u8; 4]>::try_from(size).ok())
        else {
            return UNLABELLED;
        };
        // A box size of 1 means a 64-bit size follows, and the brand after it.
        let brand_at = if u32::from_be_bytes(size) == 1 { 16 } else { 8 };
        let Some(brand) = head.get(brand_at..brand_at + 4) else {
            return UNLABELLED;
        };
        if AUDIO_BRANDS.iter().any(|audio| brand == audio.as_slice()) {
            return "audio/mp4";
        }
        if PICTURE_BRANDS
            .iter()
            .any(|picture| brand == picture.as_slice())
        {
            return UNLABELLED;
        }
        return "video/mp4";
    }
    let riff = |form: &[u8; 4]| head.starts_with(b"RIFF") && head.get(8..12) == Some(form);
    let mpeg_frame = head.len() >= 2 && head[0] == 0xFF && head[1] & 0xE0 == 0xE0;
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        "video/webm"
    } else if riff(b"AVI ") {
        "video/x-msvideo"
    } else if head.starts_with(b"OggS") {
        "application/ogg"
    } else if head.starts_with(b"ID3") || mpeg_frame {
        "audio/mpeg"
    } else if riff(b"WAVE") {
        "audio/wave"
    } else {
        UNLABELLED
    }
}

/// What the server labels a file it doesn't recognise.
const UNLABELLED: &str = "application/octet-stream";

#[cfg(test)]
mod tests {
    //! Existing Desktop classifier fixtures, including local voice notes and picture size limits.

    use super::*;

    #[test]
    fn pictures_are_told_from_files_by_their_first_bytes() {
        assert_eq!(
            classify_attachment_preview(b"\xFF\xD8\xFF\xE0", 10, "a.jpg"),
            AttachmentKind::Image
        );
        assert_eq!(
            classify_attachment_preview(b"\x89PNG\r\n\x1a\n", 10, "a.png"),
            AttachmentKind::Image
        );
        assert_eq!(
            classify_attachment_preview(b"RIFF\0\0\0\0WEBP", 10, "a.webp"),
            AttachmentKind::Image
        );
        assert_eq!(
            classify_attachment_preview(b"GIF89a", 10, "a.gif"),
            AttachmentKind::Gif
        );
        assert_eq!(
            classify_attachment_preview(b"%PDF-1.7", 10, "a.pdf"),
            AttachmentKind::File
        );
        assert_eq!(
            classify_attachment_preview(b"\0\0\0\x18ftypheic", 10, "a.heic"),
            AttachmentKind::File
        );
    }

    #[test]
    fn videos_are_what_the_server_will_call_video() {
        let mp4 = b"\0\0\0\x20ftypisom\0\0\x02\0";
        assert_eq!(
            classify_attachment_preview(mp4, 10, "clip.mp4"),
            AttachmentKind::Video
        );
        assert_eq!(
            classify_attachment_preview(b"\0\0\0\x14ftypqt  \0\0\0\0", 10, "a.mov"),
            AttachmentKind::Video
        );
        assert_eq!(
            classify_attachment_preview(&[0x1A, 0x45, 0xDF, 0xA3, 0x9F], 10, "a.webm"),
            AttachmentKind::Video
        );
        assert_eq!(
            classify_attachment_preview(b"RIFF\0\0\0\0AVI LIST", 10, "a.avi"),
            AttachmentKind::Video
        );
        // A video is a video at any size: its first frame is read, not the whole decoded.
        assert_eq!(
            classify_attachment_preview(mp4, 90 << 20, "clip.mp4"),
            AttachmentKind::Video
        );
    }

    #[test]
    fn audio_is_told_by_its_bytes_and_its_name_as_a_sent_message_will_be() {
        assert_eq!(
            classify_attachment_preview(b"\0\0\0\x20ftypM4A \0\0\0\0", 10, "a.m4a"),
            AttachmentKind::Audio
        );
        // Android's voice note: an MP4 the server calls video, named as audio.
        let voice = b"\0\0\0\x18ftypmp42\0\0\0\0";
        assert_eq!(
            classify_attachment_preview(voice, 10, "Voice note 2026-11-25 10.00.00.m4a"),
            AttachmentKind::Audio
        );
        assert_eq!(
            classify_attachment_preview(voice, 10, "clip.mp4"),
            AttachmentKind::Video
        );
        assert_eq!(
            classify_attachment_preview(b"OggS\0\x02", 10, "track.ogg"),
            AttachmentKind::Audio
        );
        assert_eq!(
            classify_attachment_preview(b"ID3\x04\0", 10, "song.mp3"),
            AttachmentKind::Audio
        );
        assert_eq!(
            classify_attachment_preview(b"\xFF\xFB\x90\x64", 10, "song.mp3"),
            AttachmentKind::Audio
        );
        assert_eq!(
            classify_attachment_preview(b"RIFF\0\0\0\0WAVEfmt ", 10, "a.wav"),
            AttachmentKind::Audio
        );
        // Unknown to the server, an audio name makes it audio: FLAC.
        assert_eq!(
            classify_attachment_preview(b"fLaC\0\0\0\x22", 10, "a.flac"),
            AttachmentKind::Audio
        );
        assert_eq!(
            classify_attachment_preview(b"export const", 10, "main.ts"),
            AttachmentKind::File
        );
    }

    #[test]
    fn a_picture_too_large_to_decode_is_a_file_tile() {
        assert_eq!(
            classify_attachment_preview(b"\xFF\xD8\xFF\xE0", MAX_PICTURE_BYTES + 1, "a.jpg"),
            AttachmentKind::File
        );
    }

    #[test]
    fn extended_iso_boxes_and_short_headers_keep_the_existing_classification() {
        let extended = b"\0\0\0\x01ftyp\0\0\0\0\0\0\0\x18M4A ";
        assert_eq!(
            classify_attachment_preview(extended, 24, "voice"),
            AttachmentKind::Audio
        );
        for count in 0..extended.len() {
            let _ = classify_attachment_preview(&extended[..count], 24, "file");
        }
        assert_eq!(
            classify_attachment_preview(b"\0\0\0\x18ftypavif", 24, "image.avif"),
            AttachmentKind::File
        );
    }
}
