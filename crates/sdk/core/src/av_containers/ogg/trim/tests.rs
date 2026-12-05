//! Packet lengths from the table-of-contents byte, and RFC 7845's timeline on streams laid out
//! page by page: each page's packet count and granule position as given.

use super::super::{CONTINUED, FIRST, LAST, Page};
use super::{grid, packet_samples, trim};
use crate::av_containers::{AvError, UnsupportedMedia};
use std::io::Cursor;

#[test]
fn a_packet_says_how_long_it_plays() {
    // CELT fullband 20 ms, one frame: what the recorder writes.
    assert_eq!(packet_samples(&[0xF8]), Some(960));
    // SILK 60 ms, two frames.
    assert_eq!(packet_samples(&[0x19]), Some(5760));
    // Code 3 with three 2.5 ms frames.
    assert_eq!(packet_samples(&[0x83, 3]), Some(360));
    // Code 3 claiming more than 120 ms, or no frames.
    assert_eq!(packet_samples(&[0x1B, 3]), None);
    assert_eq!(packet_samples(&[0x83, 0]), None);
    assert_eq!(packet_samples(&[]), None);
}

const PRE_SKIP: u16 = 312;

/// An Ogg Opus stream of 20 ms packets (one byte each), its audio pages holding `pages`'
/// packet counts and granule positions; the last page ends the stream.
fn stream(pages: &[(usize, u64)]) -> Vec<u8> {
    let page = |flags, granule: u64, lacing: Vec<u8>, body: Vec<u8>| Page {
        flags,
        granule: granule.to_le_bytes(),
        serial: 7,
        sequence: 0,
        lacing,
        body,
    };
    let mut head = b"OpusHead\x01\x01".to_vec();
    head.extend_from_slice(&PRE_SKIP.to_le_bytes());
    head.extend_from_slice(&48_000_u32.to_le_bytes());
    head.extend_from_slice(&[0, 0, 0]);
    let tags = b"OpusTags\0\0\0\0\0\0\0\0".to_vec();
    let mut out = page(FIRST, 0, vec![19], head).bytes(0);
    out.extend(page(0, 0, vec![16], tags).bytes(1));
    for (index, &(packets, granule)) in pages.iter().enumerate() {
        let flags = if index + 1 == pages.len() { LAST } else { 0 };
        let sequence = u32::try_from(index + 2).unwrap();
        out.extend(page(flags, granule, vec![1; packets], vec![0xF8; packets]).bytes(sequence));
    }
    out
}

fn refused(pages: &[(usize, u64)]) -> bool {
    grid(&mut Cursor::new(stream(pages))) == Err(AvError::Unsupported(UnsupportedMedia::Trim))
}

#[test]
fn a_positive_origin_and_end_trimming_are_the_stream_s_timeline() {
    // Starting 9_600 samples in, three pages of 25 packets, the last ending 648 samples early.
    let pages = [
        (25, 9_600 + 24_000),
        (25, 9_600 + 48_000),
        (25, 9_600 + 72_000 - 648),
    ];
    let timeline = grid(&mut Cursor::new(stream(&pages))).unwrap().unwrap();
    assert_eq!(timeline.duration_us(), (72_000 - 648 - 312) * 1_000 / 48);
    assert_eq!(timeline.start_us(), (9_600 - 312) * 1_000 / 48);
    let mut out = Vec::new();
    // Packet boundaries on the grid fall at 960k less the pre-skip: packets 50 to 62 kept.
    let (start, end) = (50 * 960 - 312, 63 * 960 - 312);
    trim(&mut Cursor::new(stream(&pages)), &mut out, (start, end)).unwrap();
    // The cut starts its own timeline at zero and plays exactly what was kept.
    let cut = grid(&mut Cursor::new(out)).unwrap().unwrap();
    assert_eq!(
        (cut.start_us(), cut.duration_us()),
        (0, 13 * 960 * 1_000 / 48)
    );
}

#[test]
fn the_recording_that_failed_is_refused() {
    // Page by page as a desktop recording wrote it: 111 packets of 20 ms (2.2 s), granules
    // running ahead of them from the second audio page on (5 s), the microphone having
    // delivered audio with holes.
    let pages = [
        (6, 5_760),
        (4, 12_508),
        (3, 19_522),
        (3, 26_579),
        (3, 33_637),
        (3, 40_687),
        (3, 47_728),
        (1, 48_688),
        (3, 55_718),
        (3, 62_741),
        (3, 69_756),
        (3, 76_764),
        (4, 84_726),
        (3, 91_723),
        (3, 98_715),
        (3, 105_703),
        (3, 112_687),
        (4, 120_628),
        (3, 127_606),
        (3, 134_582),
        (3, 141_556),
        (3, 148_528),
        (4, 156_461),
        (3, 163_433),
        (3, 170_404),
        (3, 177_374),
        (3, 184_344),
        (4, 192_274),
        (3, 199_244),
        (3, 206_214),
        (3, 213_184),
        (3, 220_155),
        (1, 225_206),
        (3, 228_086),
        (3, 235_056),
        (2, 240_900),
    ];
    // Its granules are wrong for its packets, so the walker reads them at face value, but no
    // trim can be placed on them.
    assert_eq!(pages.iter().map(|page| page.0).sum::<usize>(), 111);
    assert!(refused(&pages));
}

#[test]
fn any_page_off_its_samples_is_refused() {
    let good = [(25, 24_000), (25, 48_000), (25, 72_000 - 168)];
    assert!(!refused(&good));
    // One sample ahead, or one behind, on a page in the middle.
    assert!(refused(&[(25, 24_000), (25, 48_001), (25, 72_000 - 168)]));
    assert!(refused(&[(25, 24_000), (25, 47_999), (25, 72_000 - 168)]));
    // An origin below zero: the first page claims fewer samples than its packets.
    assert!(refused(&[(25, 23_040), (25, 47_040), (25, 71_040)]));
    // The last page trimming more than the packets completing on it.
    assert!(refused(&[(25, 24_000), (25, 48_000), (2, 48_000)]));
}

#[test]
fn a_granule_outside_the_signed_range_is_malformed_and_never_wraps() {
    let malformed =
        |pages: &[(usize, u64)]| grid(&mut Cursor::new(stream(pages))) == Err(AvError::Malformed);
    // −1 (no packet ends here) on pages where packets do end, first or later.
    assert!(malformed(&[(25, u64::MAX), (25, 48_000)]));
    assert!(malformed(&[(25, 24_000), (25, u64::MAX)]));
    // The most negative position.
    assert!(malformed(&[(25, 1 << 63)]));
    // The top of the signed range is a position, but this timeline can't reach it: refused,
    // with origin plus samples past it computed without wrapping.
    let top = u64::try_from(i64::MAX).unwrap();
    assert!(refused(&[(25, top), (25, top)]));
    assert!(refused(&[(25, 24_000), (25, top)]));
}

#[test]
fn a_page_where_no_packet_ends_keeps_its_minus_one() {
    // One 20 ms packet, then a second spread over two pages: the page it starts on completes
    // nothing and says −1, as RFC 3533 asks.
    let page = |flags, granule: u64, lacing: Vec<u8>, body: Vec<u8>, sequence| {
        Page {
            flags,
            granule: granule.to_le_bytes(),
            serial: 7,
            sequence: 0,
            lacing,
            body,
        }
        .bytes(sequence)
    };
    // The identification and comment pages alone, then the audio pages by hand.
    let mut bytes = stream(&[]);
    bytes.extend(page(0, 960, vec![1], vec![0xF8], 2));
    let mut spread = vec![0xF8];
    spread.resize(255, 0);
    bytes.extend(page(0, u64::MAX, vec![255], spread, 3));
    bytes.extend(page(CONTINUED | LAST, 1_920, vec![10], vec![0; 10], 4));
    let timeline = grid(&mut Cursor::new(bytes)).unwrap().unwrap();
    assert_eq!(timeline.duration_us(), (1_920 - 312) * 1_000 / 48);
}
