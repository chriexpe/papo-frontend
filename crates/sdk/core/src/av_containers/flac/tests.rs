//! Blocks, tags and frame boundaries on synthetic FLAC files whose frames carry valid
//! checksums but no real audio.

use super::*;
use std::io::Cursor;

const SECRET: &[u8] = b"GPS-SECRET-48.8584N";

pub(crate) fn block(kind: u8, last: bool, body: &[u8]) -> Vec<u8> {
    let length = u32::try_from(body.len()).unwrap().to_be_bytes();
    let mut bytes = vec![kind | if last { LAST_BLOCK } else { 0 }];
    bytes.extend_from_slice(&length[1..]);
    bytes.extend_from_slice(body);
    bytes
}

pub(crate) fn stream_info() -> Vec<u8> {
    let mut body = vec![0x10, 0x00, 0x10, 0x00]; // block sizes 4096
    body.extend_from_slice(&[0; 6]); // frame sizes unknown
    // 44.1 kHz, mono, 16 bits, no total.
    body.extend_from_slice(&[0x0A, 0xC4, 0x40, 0xF0, 0, 0, 0, 0]);
    body.extend_from_slice(&[0; 16]);
    body
}

/// A fixed-blocksize frame numbered `number` (< 128) whose body is `fill` bytes of `filler`.
pub(crate) fn frame(number: u8, filler: u8, fill: usize) -> Vec<u8> {
    // 4096 samples (code 12), 44.1 kHz (9), mono (0), 16 bits (4).
    let mut bytes = vec![0xFF, 0xF8, 0xC9, 0x08, number];
    bytes.push(crc::flac8(&bytes));
    bytes.extend(std::iter::repeat_n(filler, fill));
    let sum = crc::flac16(&bytes);
    bytes.extend_from_slice(&sum.to_be_bytes());
    bytes
}

fn frames_bytes() -> Vec<u8> {
    [frame(0, 1, 50), frame(1, 2, 70), frame(2, 0xFF, 40)].concat()
}

fn file(blocks: &[Vec<u8>]) -> Vec<u8> {
    [b"fLaC".to_vec(), blocks.concat(), frames_bytes()].concat()
}

fn cleaned(file: &[u8]) -> Result<Vec<u8>, AvError> {
    let mut out = Vec::new();
    clean(&mut Cursor::new(file.to_vec()), &mut out)?;
    Ok(out)
}

fn walked(file: &[u8]) -> Result<Walked, AvError> {
    walk(&mut Cursor::new(file.to_vec()))
}

#[test]
fn frame_headers_are_checked_with_their_crc8() {
    let good = frame(3, 0, 10);
    assert_eq!(header_length(&good), Some(6));
    let mut bad = good.clone();
    bad[5] ^= 1;
    assert_eq!(header_length(&bad), None);
}

#[test]
fn comments_pictures_padding_and_tags_go_and_the_frames_stay() {
    let mut comment = b"\x05\0\0\0vend\x01\0\0\0".to_vec();
    comment.extend_from_slice(&u32::try_from(SECRET.len()).unwrap().to_le_bytes());
    comment.extend_from_slice(SECRET);
    let mut tagged = b"ID3\x04\0\0\0\0\0\x13".to_vec();
    tagged.extend_from_slice(SECRET);
    tagged.extend(file(&[
        block(STREAMINFO, false, &stream_info()),
        block(4, false, &comment),
        block(SEEKTABLE, false, &[0; 18]),
        block(6, false, SECRET),
        block(1, true, &[0; 64]),
    ]));
    let mut id3v1 = b"TAG".to_vec();
    id3v1.extend_from_slice(SECRET);
    id3v1.resize(128, 0);
    tagged.extend(id3v1);
    assert!(!walked(&tagged).unwrap().clean);
    let out = cleaned(&tagged).unwrap();
    let expected = file(&[
        block(STREAMINFO, false, &stream_info()),
        block(SEEKTABLE, true, &[0; 18]),
    ]);
    assert_eq!(out, expected);
    assert!(walked(&out).unwrap().clean);
}

#[test]
fn a_lone_stream_info_becomes_the_last_block() {
    let source = file(&[
        block(STREAMINFO, false, &stream_info()),
        block(1, true, &[0; 8]),
    ]);
    let out = cleaned(&source).unwrap();
    assert_eq!(out, file(&[block(STREAMINFO, true, &stream_info())]));
}

#[test]
fn frame_boundaries_follow_the_checksums() {
    let bytes = frames_bytes();
    let end = u64::try_from(bytes.len()).unwrap();
    let found = frames(&mut Cursor::new(bytes), 0, end).unwrap();
    let lengths: Vec<u64> = found.iter().map(|frame| frame.length).collect();
    assert_eq!(lengths, vec![58, 78, 48]);
}

#[test]
fn damaged_or_padded_frames_are_refused() {
    let mut damaged = file(&[block(STREAMINFO, true, &stream_info())]);
    let last = damaged.len() - 10;
    damaged[last] ^= 0x40;
    assert_eq!(cleaned(&damaged), Err(AvError::Malformed));
    let mut trailing = file(&[block(STREAMINFO, true, &stream_info())]);
    trailing.extend_from_slice(SECRET);
    assert_eq!(cleaned(&trailing), Err(AvError::Malformed));
    let no_frames = [b"fLaC".to_vec(), block(STREAMINFO, true, &stream_info())].concat();
    assert_eq!(cleaned(&no_frames), Err(AvError::Empty));
}

#[test]
fn a_frame_header_cut_after_its_fixed_fields_is_not_a_header() {
    assert_eq!(header_length(&[0xFF, 0xF8, 0xC9, 0x08]), None);
    assert_eq!(header_length(&[0xFF, 0xF8, 0xC9]), None);
    assert_eq!(header_length(&[]), None);
}
