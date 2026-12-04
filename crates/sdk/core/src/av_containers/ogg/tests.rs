//! Page- and packet-level checks on synthetic Ogg streams whose audio packets are opaque bytes.

use super::headers::{
    FLAC_COMMENT, FLAC_COMMENT_BODY, FLAC_LAST_BLOCK, FLAC_SEEKTABLE, OPUS_TAGS, VORBIS_COMMENT,
    VORBIS_IDENT_BYTES, lacing_of,
};
use super::*;
use std::io::Cursor;

const SECRET: &[u8] = b"GPS-SECRET-48.8584N";
const SERIAL: u32 = 0x1234_5678;

fn page(flags: u8, sequence: u32, granule: u64, packets: &[&[u8]]) -> Vec<u8> {
    let mut lacing = Vec::new();
    for packet in packets {
        lacing.extend(lacing_of(packet.len()));
    }
    Page {
        flags,
        granule: granule.to_le_bytes(),
        serial: SERIAL,
        sequence,
        lacing,
        body: packets.concat(),
    }
    .bytes(sequence)
}

fn opus_head() -> Vec<u8> {
    let mut head = b"OpusHead\x01\x01".to_vec();
    head.extend_from_slice(&312_u16.to_le_bytes());
    head.extend_from_slice(&48_000_u32.to_le_bytes());
    head.extend_from_slice(&[0, 0, 0]);
    head
}

fn opus_tags(vendor: &[u8], comments: &[&[u8]]) -> Vec<u8> {
    let mut tags = b"OpusTags".to_vec();
    tags.extend_from_slice(&u32::try_from(vendor.len()).unwrap().to_le_bytes());
    tags.extend_from_slice(vendor);
    tags.extend_from_slice(&u32::try_from(comments.len()).unwrap().to_le_bytes());
    for comment in comments {
        tags.extend_from_slice(&u32::try_from(comment.len()).unwrap().to_le_bytes());
        tags.extend_from_slice(comment);
    }
    tags
}

fn audio() -> Vec<Vec<u8>> {
    vec![vec![0xAA; 300], vec![0xBB; 40], vec![0xCC; 70]]
}

/// An Opus stream: head, tags (on two pages when `split`), then audio pages from `first_audio`.
fn opus(tags: &[u8], first_audio: u32) -> Vec<u8> {
    let audio = audio();
    [
        page(FIRST, 0, 0, &[&opus_head()]),
        page(0, 1, 0, &[tags]),
        page(0, first_audio, 960, &[&audio[0], &audio[1]]),
        page(LAST, first_audio + 1, 1920, &[&audio[2]]),
    ]
    .concat()
}

fn cleaned(file: &[u8]) -> Result<Vec<u8>, AvError> {
    let mut out = Vec::new();
    clean(&mut Cursor::new(file.to_vec()), &mut out)?;
    Ok(out)
}

fn walked(file: &[u8]) -> Result<Walked, AvError> {
    walk(&mut Cursor::new(file.to_vec()))
}

fn pages(file: &[u8]) -> Vec<Page> {
    let mut src = Cursor::new(file.to_vec());
    std::iter::from_fn(|| read_page(&mut src).unwrap()).collect()
}

#[test]
fn opus_tags_lose_vendor_and_comments_and_audio_pages_stay() {
    let tags = opus_tags(
        b"Encoded with a phone",
        &[[b"LOCATION=", SECRET].concat().as_slice()],
    );
    let file = opus(&tags, 2);
    assert!(!walked(&file).unwrap().clean);
    let out = cleaned(&file).unwrap();
    assert!(!out.windows(SECRET.len()).any(|window| window == SECRET));
    assert!(!out.windows(5).any(|window| window == b"phone"));
    let read = pages(&out);
    assert_eq!(read.len(), 4);
    assert_eq!(read[1].body, OPUS_TAGS);
    let bodies: Vec<&[u8]> = read[2..].iter().map(|page| page.body.as_slice()).collect();
    assert_eq!(
        bodies,
        [
            [audio()[0].clone(), audio()[1].clone()].concat(),
            audio()[2].clone()
        ]
    );
    assert_eq!(read[3].granule, 1920_u64.to_le_bytes());
    assert!(walked(&out).unwrap().clean);
    assert_eq!(cleaned(&out).unwrap(), out);
}

#[test]
fn large_tags_across_pages_are_dropped_without_being_held() {
    let picture = vec![b'x'; 200_000];
    let tags = opus_tags(
        b"v",
        &[[b"METADATA_BLOCK_PICTURE=".as_slice(), &picture]
            .concat()
            .as_slice()],
    );
    // Split the tags packet over pages of 255 segments.
    let lacing = lacing_of(tags.len());
    let mut file = page(FIRST, 0, 0, &[&opus_head()]);
    let mut sequence = 1;
    let mut at = 0;
    for (index, group) in lacing.chunks(255).enumerate() {
        let length: usize = group.iter().map(|&value| usize::from(value)).sum();
        let flags = if index == 0 { 0 } else { CONTINUED };
        file.extend(
            Page {
                flags,
                granule: [0; 8],
                serial: SERIAL,
                sequence,
                lacing: group.to_vec(),
                body: tags[at..at + length].to_vec(),
            }
            .bytes(sequence),
        );
        at += length;
        sequence += 1;
    }
    file.extend(page(LAST, sequence, 960, &[&audio()[0]]));
    let out = cleaned(&file).unwrap();
    assert_eq!(pages(&out).len(), 3);
    assert!(walked(&out).unwrap().clean);
}

#[test]
fn vorbis_keeps_its_setup_and_empties_its_comment() {
    let mut ident = b"\x01vorbis\0\0\0\0\x01\x44\xac\0\0".to_vec();
    ident.resize(VORBIS_IDENT_BYTES, 0);
    let comment = [
        b"\x03vorbis\x04\0\0\0Lavf\x01\0\0\0".as_slice(),
        b"\x13\0\0\0",
        SECRET,
        b"\x01",
    ]
    .concat();
    let setup = b"\x05vorbis setup bits".to_vec();
    let file = [
        page(FIRST, 0, 0, &[&ident]),
        page(0, 1, 0, &[&comment, &setup]),
        page(LAST, 2, 128, &[&audio()[0]]),
    ]
    .concat();
    let out = cleaned(&file).unwrap();
    let read = pages(&out);
    assert_eq!(read[1].body, [VORBIS_COMMENT, &setup].concat());
    assert!(!out.windows(SECRET.len()).any(|window| window == SECRET));
    assert!(walked(&out).unwrap().clean);
}

#[test]
fn ogg_flac_keeps_the_seek_table_and_counts_again() {
    let mut ident = b"\x7FFLAC\x01\x00\x00\x03fLaC".to_vec();
    ident.push(0); // STREAMINFO, not last
    ident.extend_from_slice(&[0, 0, 34]);
    ident.extend_from_slice(&[0x11; 34]);
    let comment = [[FLAC_COMMENT, 0, 0, 19].as_slice(), SECRET].concat();
    let picture = [[6_u8, 0, 0, 19].as_slice(), SECRET].concat();
    let table = [
        [FLAC_SEEKTABLE | FLAC_LAST_BLOCK, 0, 0, 18].as_slice(),
        &[0x22; 18],
    ]
    .concat();
    let file = [
        page(FIRST, 0, 0, &[&ident]),
        page(0, 1, 0, &[&comment, &picture, &table]),
        page(LAST, 2, 4096, &[&flac_frame()]),
    ]
    .concat();
    let out = cleaned(&file).unwrap();
    let read = pages(&out);
    assert_eq!(&read[0].body[7..9], &[0, 2]);
    let expected_comment = [[FLAC_COMMENT, 0, 0, 8].as_slice(), FLAC_COMMENT_BODY].concat();
    let expected_table = [
        [FLAC_SEEKTABLE | FLAC_LAST_BLOCK, 0, 0, 18].as_slice(),
        &[0x22; 18],
    ]
    .concat();
    assert_eq!(read[1].body, [expected_comment, expected_table].concat());
    assert!(walked(&out).unwrap().clean);
}

#[test]
fn a_bad_crc_junk_or_a_second_stream_is_refused() {
    let file = opus(&opus_tags(b"v", &[]), 2);
    let mut damaged = file.clone();
    let last = damaged.len() - 1;
    damaged[last] ^= 1;
    assert_eq!(cleaned(&damaged), Err(AvError::Malformed));
    let mut junk = file.clone();
    junk.extend_from_slice(SECRET);
    assert_eq!(cleaned(&junk), Err(AvError::Malformed));
    let mut chained = file.clone();
    chained.extend(page(FIRST, 0, 0, &[&opus_head()]));
    assert_eq!(
        cleaned(&chained),
        Err(AvError::Unsupported(UnsupportedMedia::Multiplexed))
    );
    let theora = page(FIRST, 0, 0, &[b"\x80theora"]);
    assert_eq!(
        cleaned(&theora),
        Err(AvError::Unsupported(UnsupportedMedia::Codec))
    );
    let headers_only = [
        page(FIRST, 0, 0, &[&opus_head()]),
        page(0, 1, 0, &[&opus_tags(b"v", &[])]),
    ]
    .concat();
    assert_eq!(cleaned(&headers_only), Err(AvError::Empty));
}

#[test]
fn audio_sharing_the_tags_page_is_refused() {
    let file = [
        page(FIRST, 0, 0, &[&opus_head()]),
        page(LAST, 1, 960, &[&opus_tags(b"v", &[]), &audio()[1]]),
    ]
    .concat();
    assert_eq!(cleaned(&file), Err(AvError::Malformed));
}

#[test]
fn a_clean_stream_numbered_on_is_its_own_cleaning() {
    let file = opus(OPUS_TAGS, 2);
    assert!(walked(&file).unwrap().clean);
    assert_eq!(cleaned(&file).unwrap(), file);
    let gap = opus(OPUS_TAGS, 5);
    assert!(!walked(&gap).unwrap().clean);
}

fn flac_frame() -> Vec<u8> {
    [&[0xFF_u8, 0xF8][..], &[0x55; 30]].concat()
}

#[test]
fn ogg_flac_metadata_beyond_its_count_is_refused() {
    let mut ident = b"\x7FFLAC\x01\x00\x00\x01fLaC".to_vec();
    ident.extend_from_slice(&[0, 0, 0, 34]);
    ident.extend_from_slice(&[0x11; 34]);
    // The count says one header after the identification, but the comment is not flagged last:
    // the picture after it would ride among the audio.
    let comment = [[FLAC_COMMENT, 0, 0, 19].as_slice(), SECRET].concat();
    let picture = [[6 | FLAC_LAST_BLOCK, 0, 0, 19].as_slice(), SECRET].concat();
    let file = [
        page(FIRST, 0, 0, &[&ident]),
        page(0, 1, 0, &[&comment]),
        page(0, 2, 0, &[&picture]),
        page(LAST, 3, 4096, &[&flac_frame()]),
    ]
    .concat();
    assert_eq!(cleaned(&file), Err(AvError::Malformed));
}

#[test]
fn headers_among_the_audio_or_padded_identification_are_refused() {
    let file = [
        page(FIRST, 0, 0, &[&opus_head()]),
        page(0, 1, 0, &[&opus_tags(b"v", &[])]),
        page(LAST, 2, 960, &[&opus_tags(b"v", &[SECRET])]),
    ]
    .concat();
    assert_eq!(cleaned(&file), Err(AvError::Malformed));
    let padded = [opus_head(), SECRET.to_vec()].concat();
    let file = [
        page(FIRST, 0, 0, &[&padded]),
        page(0, 1, 0, &[&opus_tags(b"v", &[])]),
        page(LAST, 2, 960, &[&audio()[0]]),
    ]
    .concat();
    assert_eq!(cleaned(&file), Err(AvError::Malformed));
}

#[test]
fn a_short_or_mislabelled_ogg_flac_seek_table_is_refused() {
    let mut ident = b"\x7FFLAC\x01\x00\x00\x02fLaC".to_vec();
    ident.extend_from_slice(&[0, 0, 0, 34]);
    ident.extend_from_slice(&[0x11; 34]);
    let comment = [FLAC_COMMENT, 0, 0, 0].to_vec();
    for table in [
        vec![FLAC_SEEKTABLE | FLAC_LAST_BLOCK],
        vec![FLAC_SEEKTABLE | FLAC_LAST_BLOCK, 0, 0],
        [
            [FLAC_SEEKTABLE | FLAC_LAST_BLOCK, 0, 0, 36].as_slice(),
            &[0x22; 18],
        ]
        .concat(),
    ] {
        let file = [
            page(FIRST, 0, 0, &[&ident]),
            page(0, 1, 0, &[&comment, &table]),
            page(LAST, 2, 4096, &[&flac_frame()]),
        ]
        .concat();
        assert_eq!(cleaned(&file), Err(AvError::Malformed), "{table:?}");
    }
}
