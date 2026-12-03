//! Recognises an audio or video container by its magic bytes, never by its name or declared
//! type.

use super::{AvError, MediaContainer, UnsupportedMedia, stream};
use std::io::{Read, Seek};

/// Bytes read from the start of the file (and again after a leading `ID3v2` tag).
const HEAD_BYTES: usize = 16;
/// Leading `ID3v2` tags looked past, at most.
const MAX_LEADING_TAGS: usize = 8;

/// The cleanable container a file is, `None` for a file that is not recognised as audio or
/// video, or the typed refusal of a recognised one the SDK does not clean.
pub(super) fn sniff<R: Read + Seek>(src: &mut R) -> Result<Option<MediaContainer>, AvError> {
    let mut head = [0_u8; HEAD_BYTES];
    let read = stream::read_up_to(src, &mut head)?;
    let head = &head[..read];
    if id3v2_length(head).is_none() {
        // Picture brands (HEIC, AVIF) are the image path's, which looks first.
        if super::iso_bmff::recognised(src)? {
            return Ok(Some(MediaContainer::Mp4));
        }
        let found = recognised(head)?;
        if found == Some(MediaContainer::Mp3) && !confirmed_mpeg(src, 0)? {
            // A plausible header alone (UTF-16 text starts like one) is not MPEG audio.
            return Ok(None);
        }
        return Ok(found);
    }
    // ID3v2 tags can precede MPEG audio or (against the specification, but common) FLAC.
    let mut at = 0;
    for _ in 0..MAX_LEADING_TAGS {
        stream::seek(src, at)?;
        let mut tag = [0_u8; 10];
        let read = stream::read_up_to(src, &mut tag)?;
        let Some(length) = id3v2_length(&tag[..read]) else {
            break;
        };
        at = at.checked_add(length).ok_or(AvError::Malformed)?;
    }
    stream::seek(src, at)?;
    let mut after = [0_u8; 4];
    let read = stream::read_up_to(src, &mut after)?;
    let after = &after[..read];
    if after.starts_with(b"fLaC") {
        Ok(Some(MediaContainer::Flac))
    } else if is_mpeg_audio(after) && confirmed_mpeg(src, at)? {
        Ok(Some(MediaContainer::Mp3))
    } else if is_adts(after) {
        Err(AvError::Unsupported(UnsupportedMedia::Container))
    } else {
        Err(AvError::Malformed)
    }
}

/// Whether the MPEG audio frame at `at` is followed by another frame header, a known tag or the
/// end of the file.
fn confirmed_mpeg<R: Read + Seek>(src: &mut R, at: u64) -> Result<bool, AvError> {
    stream::seek(src, at)?;
    let mut head = [0_u8; 4];
    let read = stream::read_up_to(src, &mut head)?;
    let Some(length) = super::mp3::frame_length(&head[..read]) else {
        return Ok(false);
    };
    stream::seek(src, at + length)?;
    let mut next = [0_u8; 4];
    let read = stream::read_up_to(src, &mut next)?;
    let next = &next[..read];
    let tag = [b"TAG".as_slice(), b"APET", b"LYRI", b"ID3"]
        .iter()
        .any(|marker| next.starts_with(marker));
    Ok(read == 0 || tag || is_mpeg_audio(next))
}

fn recognised(head: &[u8]) -> Result<Option<MediaContainer>, AvError> {
    let riff = |form: &[u8; 4]| head.get(8..12) == Some(form.as_slice());
    if head.starts_with(b"OggS") {
        return Ok(Some(MediaContainer::Ogg));
    }
    if head.starts_with(b"RIFF") && riff(b"WAVE") {
        return Ok(Some(MediaContainer::Wav));
    }
    if (head.starts_with(b"RF64") || head.starts_with(b"BW64")) && riff(b"WAVE") {
        return Err(AvError::Unsupported(UnsupportedMedia::Rf64));
    }
    if head.starts_with(b"fLaC") {
        return Ok(Some(MediaContainer::Flac));
    }
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Ok(Some(MediaContainer::Matroska));
    }
    if is_mpeg_audio(head) {
        return Ok(Some(MediaContainer::Mp3));
    }
    let unsupported: [&[u8]; 8] = [
        b"caff",
        b"#!AMR",
        b"MAC ",
        b"wvpk",
        b"FLV\x01",
        b"\0\0\x01\xBA",
        // ASF (WMA, WMV): the header object's GUID.
        b"\x30\x26\xB2\x75\x8E\x66\xCF\x11",
        b"DSD ",
    ];
    let aiff = head.starts_with(b"FORM") && (riff(b"AIFF") || riff(b"AIFC"));
    let avi = head.starts_with(b"RIFF") && riff(b"AVI ");
    if aiff
        || avi
        || is_adts(head)
        || unsupported
            .iter()
            .any(|signature| head.starts_with(signature))
    {
        return Err(AvError::Unsupported(UnsupportedMedia::Container));
    }
    Ok(None)
}

/// The whole length of a leading `ID3v2` tag (header, body and footer), if the file starts with
/// one.
pub(super) fn id3v2_length(head: &[u8]) -> Option<u64> {
    if head.len() < 10 || !head.starts_with(b"ID3") || head[3] == 0xFF || head[4] == 0xFF {
        return None;
    }
    let size = synchsafe(&head[6..10])?;
    let footer = if head[5] & 0x10 == 0 { 0 } else { 10 };
    Some(10 + u64::from(size) + footer)
}

/// A 28-bit integer stored seven bits a byte, as `ID3v2` sizes are.
pub(super) fn synchsafe(bytes: &[u8]) -> Option<u32> {
    if bytes.len() != 4 || bytes.iter().any(|byte| byte & 0x80 != 0) {
        return None;
    }
    Some(
        bytes
            .iter()
            .fold(0_u32, |value, &byte| (value << 7) | u32::from(byte)),
    )
}

/// An MPEG audio frame header: sync, a known version and layer, a bitrate and sample rate that
/// exist.
fn is_mpeg_audio(head: &[u8]) -> bool {
    super::mp3::frame_length(head).is_some()
}

/// An ADTS (raw AAC) frame header: MPEG sync with layer bits `00`.
fn is_adts(head: &[u8]) -> bool {
    head.len() >= 2 && head[0] == 0xFF && head[1] & 0xF6 == 0xF0
}

#[cfg(test)]
mod tests {
    //! What is cleaned, what is refused, and what passes as not audio or video.

    use super::*;
    use std::io::Cursor;

    fn sniffed(bytes: &[u8]) -> Result<Option<MediaContainer>, AvError> {
        sniff(&mut Cursor::new(bytes.to_vec()))
    }

    #[test]
    fn the_cleanable_containers_are_recognised_by_magic() {
        assert_eq!(sniffed(b"OggS\0\x02"), Ok(Some(MediaContainer::Ogg)));
        assert_eq!(
            sniffed(b"RIFF\x24\0\0\0WAVEfmt "),
            Ok(Some(MediaContainer::Wav))
        );
        assert_eq!(sniffed(b"fLaC\0\0\0\x22"), Ok(Some(MediaContainer::Flac)));
        // MPEG-1 layer III, 128 kbit/s, 44.1 kHz: two frames.
        let mut mp3 = vec![0xFF, 0xFB, 0x90, 0x64];
        mp3.resize(417, 0);
        mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
        assert_eq!(sniffed(&mp3), Ok(Some(MediaContainer::Mp3)));
        // A lone frame header followed by other bytes is not MPEG audio: UTF-16 text starts
        // like one.
        let mut text = vec![0xFF, 0xFE, 0x48, 0x00];
        text.extend(b"e\0l\0l\0o\0".repeat(80));
        assert_eq!(sniffed(&text), Ok(None));
    }

    #[test]
    fn an_id3v2_tag_is_looked_past() {
        let mut flac = b"ID3\x04\0\0\0\0\0\x02xx".to_vec();
        flac.extend_from_slice(b"fLaC");
        assert_eq!(sniffed(&flac), Ok(Some(MediaContainer::Flac)));
        let mut mp3 = b"ID3\x03\0\0\0\0\0\0ID3\x03\0\0\0\0\0\0".to_vec();
        mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
        mp3.resize(20 + 417, 0);
        assert_eq!(sniffed(&mp3), Ok(Some(MediaContainer::Mp3)));
        let junk = b"ID3\x03\0\0\0\0\0\0nothing".to_vec();
        assert_eq!(sniffed(&junk), Err(AvError::Malformed));
    }

    #[test]
    fn recognised_containers_without_a_cleaner_are_typed_refusals() {
        let container = Err(AvError::Unsupported(UnsupportedMedia::Container));
        assert_eq!(sniffed(b"FORM\0\0\0\x10AIFFCOMM"), container);
        assert_eq!(sniffed(b"RIFF\0\0\0\0AVI LIST"), container);
        assert_eq!(sniffed(&[0xFF, 0xF1, 0x50, 0x80]), container);
        assert_eq!(
            sniffed(b"\x30\x26\xB2\x75\x8E\x66\xCF\x11\xA6\xD9"),
            container
        );
        assert_eq!(
            sniffed(b"RF64\xFF\xFF\xFF\xFFWAVEds64"),
            Err(AvError::Unsupported(UnsupportedMedia::Rf64))
        );
    }

    #[test]
    fn iso_media_is_recognised_by_its_first_box() {
        let mp4 = Ok(Some(MediaContainer::Mp4));
        assert_eq!(sniffed(b"\0\0\0\x10ftypisom\0\0\0\0"), mp4);
        assert_eq!(sniffed(b"\0\0\0\x08wide\0\0\0\x08mdat"), mp4);
        assert_eq!(sniffed(b"\0\0\0\x02ftypisom"), Ok(None));
        // Text whose fifth to eighth bytes spell a box type is not a movie.
        assert_eq!(sniffed(b"The free software foundation"), Ok(None));
        assert_eq!(sniffed(b"\0\0\0\x0cfree\0\0\0\0 and then text"), Ok(None));
        assert_eq!(
            sniffed(&[0x1A, 0x45, 0xDF, 0xA3, 0x9F]),
            Ok(Some(MediaContainer::Matroska))
        );
    }

    #[test]
    fn documents_and_text_are_not_recognised() {
        assert_eq!(sniffed(b"%PDF-1.7"), Ok(None));
        assert_eq!(sniffed(b""), Ok(None));
        // An image is the image path's.
        assert_eq!(sniffed(&[0xFF, 0xD8, 0xFF, 0xE0]), Ok(None));
    }
}
