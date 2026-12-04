//! Codec configurations that can carry tags, neutralized in place at their own length: a Vorbis
//! or Theora comment header inside Matroska's `CodecPrivate`, and FLAC metadata blocks inside Matroska's
//! `CodecPrivate` or MP4's `dfLa`.
//!
//! Owns rewriting those two structures within the bytes a container walker found. Leaves every
//! other codec configuration (`avcC`, `esds`, other `CodecPrivate`s) to the walkers, which keep
//! it as written.

use super::{AvError, patch::Patch};

const FLAC_STREAMINFO: u8 = 0;
const FLAC_PADDING: u8 = 1;
const FLAC_SEEKTABLE: u8 = 3;
const FLAC_LAST_BLOCK: u8 = 0x80;
const FLAC_STREAMINFO_BYTES: usize = 34;
const FLAC_SEEK_POINT_BYTES: usize = 18;

/// A codec whose `CodecPrivate` is its three headers, Xiph-laced: identification, comment,
/// setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Xiph {
    /// `A_VORBIS`.
    Vorbis,
    /// `V_THEORA`.
    Theora,
}

impl Xiph {
    /// How header `packet` (1 to 3) starts: its packet type, then the codec's name.
    fn magic(self, packet: usize) -> Vec<u8> {
        let (types, name): ([u8; 3], &[u8]) = match self {
            Self::Vorbis => ([1, 3, 5], b"vorbis"),
            Self::Theora => ([0x80, 0x81, 0x82], b"theora"),
        };
        [&[types[packet - 1]][..], name].concat()
    }

    fn ident_bytes(self) -> usize {
        match self {
            Self::Vorbis => 30,
            Self::Theora => 42,
        }
    }

    /// What follows an empty comment header's count: Vorbis's framing bit.
    fn trailer(self) -> &'static [u8] {
        match self {
            Self::Vorbis => &[1],
            Self::Theora => &[],
        }
    }
}

/// Matroska `A_VORBIS` or `V_THEORA`: three Xiph-laced headers. The comment header keeps its
/// length but becomes a vendor string of zeros and no comments. `bytes` starts at file offset
/// `base`.
pub(super) fn xiph(codec: Xiph, bytes: &[u8], base: u64, patch: &mut Patch) -> Result<(), AvError> {
    if bytes.first() != Some(&2) {
        return Err(AvError::Malformed);
    }
    let mut at = 1;
    let mut sizes = [0_usize; 2];
    for size in &mut sizes {
        loop {
            let byte = *bytes.get(at).ok_or(AvError::Malformed)?;
            at += 1;
            *size += usize::from(byte);
            if byte < 255 {
                break;
            }
        }
    }
    let [ident, comment] = sizes;
    let comment_at = at + ident;
    let setup_at = comment_at + comment;
    // Packet type and name, vendor length, comment count, then the trailer.
    let empty_comment = 7 + 4 + 4 + codec.trailer().len();
    let starts = |from: usize, magic: &[u8]| {
        bytes
            .get(from..)
            .is_some_and(|rest| rest.starts_with(magic))
    };
    if ident != codec.ident_bytes()
        || comment < empty_comment
        || !starts(at, &codec.magic(1))
        || !starts(comment_at, &codec.magic(2))
        || !starts(setup_at, &codec.magic(3))
    {
        return Err(AvError::Malformed);
    }
    let vendor = comment - empty_comment;
    let length_at = base + (comment_at + 7) as u64;
    patch.replace(
        length_at,
        &u32::try_from(vendor)
            .map_err(|_| AvError::Malformed)?
            .to_le_bytes(),
    );
    patch.zero(length_at + 4, vendor as u64);
    patch.replace(
        length_at + 4 + vendor as u64,
        &[&[0, 0, 0, 0][..], codec.trailer()].concat(),
    );
    Ok(())
}

/// FLAC metadata blocks filling `bytes` (from file offset `base`): `STREAMINFO` and whole
/// `SEEKTABLE`s stay, padding is zeroed, and every other block (comments, pictures, application
/// data, cue sheets) becomes padding of the same length.
pub(super) fn flac_blocks(bytes: &[u8], base: u64, patch: &mut Patch) -> Result<(), AvError> {
    let mut at = 0;
    let mut first = true;
    while at < bytes.len() {
        let header = bytes.get(at..at + 4).ok_or(AvError::Malformed)?;
        let last = header[0] & FLAC_LAST_BLOCK != 0;
        let kind = header[0] & !FLAC_LAST_BLOCK;
        let length =
            usize::from(header[1]) << 16 | usize::from(header[2]) << 8 | usize::from(header[3]);
        let body = at + 4;
        let end = body
            .checked_add(length)
            .filter(|end| *end <= bytes.len())
            .ok_or(AvError::Malformed)?;
        if last != (end == bytes.len()) || (first != (kind == FLAC_STREAMINFO)) {
            return Err(AvError::Malformed);
        }
        match kind {
            FLAC_STREAMINFO if length == FLAC_STREAMINFO_BYTES => {}
            FLAC_SEEKTABLE if length % FLAC_SEEK_POINT_BYTES == 0 => {}
            FLAC_STREAMINFO | FLAC_SEEKTABLE | 127 => return Err(AvError::Malformed),
            other => {
                if other != FLAC_PADDING {
                    patch.replace(
                        base + at as u64,
                        &[FLAC_PADDING | (header[0] & FLAC_LAST_BLOCK)],
                    );
                }
                patch.zero(base + body as u64, length as u64);
            }
        }
        first = false;
        at = end;
    }
    if first {
        return Err(AvError::Malformed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    //! The two structures neutralized at their own length.

    use super::*;
    use std::io::Cursor;

    fn applied(bytes: &[u8], fill: impl FnOnce(&mut Patch)) -> Vec<u8> {
        let mut patch = Patch::new(bytes.len() as u64);
        fill(&mut patch);
        patch.seal().unwrap();
        let mut out = Vec::new();
        patch
            .apply(&mut Cursor::new(bytes.to_vec()), &mut out)
            .unwrap();
        out
    }

    #[test]
    fn a_vorbis_comment_keeps_its_length_and_loses_its_text() {
        let mut ident = b"\x01vorbis".to_vec();
        ident.resize(30, 0);
        let comment = b"\x03vorbis\x05\0\0\0Lavf6\x01\0\0\0\x0b\0\0\0TITLE=GPS-X\x01".to_vec();
        let setup = b"\x05vorbis-setup".to_vec();
        let private = [
            vec![2, 30, u8::try_from(comment.len()).unwrap()],
            ident,
            comment.clone(),
            setup,
        ]
        .concat();
        let out = applied(&private, |patch| {
            xiph(Xiph::Vorbis, &private, 0, patch).unwrap();
        });
        assert_eq!(out.len(), private.len());
        let at = 3 + 30;
        let new_comment = &out[at..at + comment.len()];
        let vendor = comment.len() - 16;
        assert_eq!(
            &new_comment[7..11],
            &u32::try_from(vendor).unwrap().to_le_bytes()
        );
        assert!(new_comment[11..11 + vendor].iter().all(|&byte| byte == 0));
        assert_eq!(&new_comment[11 + vendor..], &[0, 0, 0, 0, 1]);
    }

    #[test]
    fn flac_comments_and_pictures_become_padding() {
        let block = |kind: u8, body: &[u8]| {
            let length = u32::try_from(body.len()).unwrap().to_be_bytes();
            [&[kind, length[1], length[2], length[3]][..], body].concat()
        };
        let blocks = [
            block(0, &[7; 34]),
            block(4, b"comment"),
            block(6 | 0x80, b"picture"),
        ]
        .concat();
        let out = applied(&blocks, |patch| flac_blocks(&blocks, 0, patch).unwrap());
        assert_eq!(
            out,
            [
                block(0, &[7; 34]),
                block(1, &[0; 7]),
                block(1 | 0x80, &[0; 7])
            ]
            .concat()
        );
        let unflagged = [block(0, &[7; 34]), block(4, b"x")].concat();
        let mut patch = Patch::new(unflagged.len() as u64);
        assert_eq!(
            flac_blocks(&unflagged, 0, &mut patch),
            Err(AvError::Malformed)
        );
    }
}
