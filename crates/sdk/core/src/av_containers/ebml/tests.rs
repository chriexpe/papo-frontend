//! Neutralizing synthetic Matroska files: tags, attachments, a title, a date, application names,
//! a subtitle track with its blocks, a CRC and a trailer, each checked in the result's own bytes.

use super::ids::*;
use super::*;
use std::io::Cursor;

const CRC32: u32 = 0xBF;

const SECRET: &[u8] = b"GPS-SECRET-48.8584N";
const FRAMES: [&[u8]; 2] = [b"keyframe-bytes", b"second-frame-bytes"];

/// An element with a minimal ID and a one- or two-byte size.
fn el(id: u32, payload: &[u8]) -> Vec<u8> {
    let id_bytes: Vec<u8> = id
        .to_be_bytes()
        .into_iter()
        .skip_while(|&byte| byte == 0)
        .collect();
    let size = if payload.len() < 127 {
        vec![0x80 | u8::try_from(payload.len()).unwrap()]
    } else {
        (0x4000 | u16::try_from(payload.len()).unwrap())
            .to_be_bytes()
            .to_vec()
    };
    [id_bytes, size, payload.to_vec()].concat()
}

/// An element of unknown size.
fn unknown(id: u32, payload: &[u8]) -> Vec<u8> {
    let id_bytes: Vec<u8> = id
        .to_be_bytes()
        .into_iter()
        .skip_while(|&byte| byte == 0)
        .collect();
    [id_bytes, vec![0xFF], payload.to_vec()].concat()
}

fn block(track: u8, frame: &[u8]) -> Vec<u8> {
    [&[0x80 | track, 0, 0, 0x80][..], frame].concat()
}

fn header(doc_type: &[u8]) -> Vec<u8> {
    el(
        EBML,
        &[el(0x4286, &[1]), el(0x4282, doc_type), el(0x4287, &[4])].concat(),
    )
}

fn body() -> Vec<u8> {
    let info = el(
        INFO,
        &[
            el(0x2A_D7B1, &[0x0F, 0x42, 0x40]),
            el(MUXING_APP, b"phone-muxer"),
            el(WRITING_APP, b"phone-writer"),
            el(0x7BA9, SECRET),
            el(0x4461, &[1, 2, 3, 4, 5, 6, 7, 8]),
        ]
        .concat(),
    );
    let tracks = el(
        TRACKS,
        &[
            el(
                TRACK_ENTRY,
                &[
                    el(TRACK_NUMBER, &[1]),
                    el(TRACK_TYPE, &[1]),
                    el(0x86, b"V_VP9"),
                    el(0x536E, SECRET),
                ]
                .concat(),
            ),
            el(
                TRACK_ENTRY,
                &[
                    el(TRACK_NUMBER, &[2]),
                    el(TRACK_TYPE, &[17]),
                    el(0x86, b"S_TEXT/UTF8"),
                ]
                .concat(),
            ),
        ]
        .concat(),
    );
    let seek = |id: u32| {
        el(
            SEEK,
            &[el(SEEK_ID, &id.to_be_bytes()), el(0x53AC, &[0, 0])].concat(),
        )
    };
    let seek_head = el(SEEK_HEAD, &[seek(INFO), seek(TAGS)].concat());
    let cluster = el(
        CLUSTER,
        &[
            el(CRC32, &[9, 9, 9, 9]),
            el(0xE7, &[0]),
            el(SIMPLE_BLOCK, &block(1, FRAMES[0])),
            el(SIMPLE_BLOCK, &block(2, SECRET)),
            el(
                BLOCK_GROUP,
                &[el(BLOCK, &block(1, FRAMES[1])), el(0x9B, &[1])].concat(),
            ),
        ]
        .concat(),
    );
    let tags = el(TAGS, &el(0x7373, SECRET));
    let attachments = el(ATTACHMENTS, &el(0x61A7, SECRET));
    [seek_head, info, tracks, cluster, tags, attachments].concat()
}

fn file(trailer: &[u8]) -> Vec<u8> {
    [header(b"webm"), el(SEGMENT, &body()), trailer.to_vec()].concat()
}

fn cleaned(file: &[u8]) -> Result<Vec<u8>, AvError> {
    let mut out = Vec::new();
    clean(&mut Cursor::new(file.to_vec()), &mut out)?;
    Ok(out)
}

fn walked(file: &[u8]) -> Result<Walked, AvError> {
    walk(&mut Cursor::new(file.to_vec()))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn identity_elements_and_other_tracks_become_void_in_place() {
    let source = file(b"");
    assert!(!walked(&source).unwrap().clean);
    let out = cleaned(&source).unwrap();
    assert_eq!(out.len(), source.len(), "offsets never move");
    assert!(!contains(&out, SECRET) && !contains(&out, b"phone"));
    assert!(!contains(&out, &[1, 2, 3, 4, 5, 6, 7, 8]), "the date goes");
    for frame in FRAMES {
        let at = source
            .windows(frame.len())
            .position(|window| window == frame)
            .unwrap();
        assert_eq!(
            &out[at..at + frame.len()],
            frame,
            "frames stay where they were"
        );
    }
    assert!(contains(&out, b"V_VP9") && !contains(&out, b"S_TEXT"));
    assert!(walked(&out).unwrap().clean);
    assert_eq!(cleaned(&out).unwrap(), out);
}

#[test]
fn whatever_follows_a_sized_segment_is_cut() {
    let out = cleaned(&file(&[b"\x00\x00trailer".as_slice(), SECRET].concat())).unwrap();
    assert_eq!(out, cleaned(&file(b"")).unwrap());
}

#[test]
fn a_live_recording_with_unknown_sizes_is_cleaned() {
    let cluster = |frame: &[u8]| {
        unknown(
            CLUSTER,
            &[el(0xE7, &[0]), el(SIMPLE_BLOCK, &block(1, frame))].concat(),
        )
    };
    let tracks = el(
        TRACKS,
        &el(
            TRACK_ENTRY,
            &[el(TRACK_NUMBER, &[1]), el(TRACK_TYPE, &[2])].concat(),
        ),
    );
    let info = el(
        INFO,
        &[el(MUXING_APP, b"browser"), el(WRITING_APP, b"browser")].concat(),
    );
    let segment = unknown(
        SEGMENT,
        &[
            info,
            tracks,
            cluster(FRAMES[0]),
            cluster(FRAMES[1]),
            el(TAGS, SECRET),
        ]
        .concat(),
    );
    let source = [header(b"webm"), segment].concat();
    let out = cleaned(&source).unwrap();
    assert_eq!(out.len(), source.len());
    assert!(!contains(&out, SECRET) && !contains(&out, b"browser"));
    assert!(contains(&out, FRAMES[0]) && contains(&out, FRAMES[1]));
    assert!(walked(&out).unwrap().clean);
}

#[test]
fn other_doc_types_second_segments_and_stray_blocks_are_refused() {
    let other = [header(b"other"), el(SEGMENT, &body())].concat();
    assert_eq!(
        cleaned(&other),
        Err(AvError::Unsupported(UnsupportedMedia::Container))
    );
    let twice = [file(b""), el(SEGMENT, &body())].concat();
    assert_eq!(
        cleaned(&twice),
        Err(AvError::Unsupported(UnsupportedMedia::Multiplexed))
    );
    let tracks = el(
        TRACKS,
        &el(
            TRACK_ENTRY,
            &[el(TRACK_NUMBER, &[1]), el(TRACK_TYPE, &[1])].concat(),
        ),
    );
    let stray = el(CLUSTER, &el(SIMPLE_BLOCK, &block(5, FRAMES[0])));
    let file = [header(b"webm"), el(SEGMENT, &[tracks, stray].concat())].concat();
    assert_eq!(cleaned(&file), Err(AvError::Malformed));
}

/// A file with one video track whose entry holds `extra`, and one kept block.
fn with_track(extra: &[u8], cluster: &[u8]) -> Vec<u8> {
    let entry = [el(TRACK_NUMBER, &[1]), el(TRACK_TYPE, &[2]), extra.to_vec()].concat();
    let tracks = el(TRACKS, &el(TRACK_ENTRY, &entry));
    let cluster = el(
        CLUSTER,
        &[el(SIMPLE_BLOCK, &block(1, FRAMES[0])), cluster.to_vec()].concat(),
    );
    [header(b"webm"), el(SEGMENT, &[tracks, cluster].concat())].concat()
}

#[test]
fn unknown_children_of_kept_masters_are_voided() {
    let video = el(
        VIDEO,
        &[el(PIXEL_WIDTH, &[64]), el(0x55FF, SECRET)].concat(),
    );
    let out = cleaned(&with_track(&video, &[])).unwrap();
    assert!(!contains(&out, SECRET));
    let cue = el(
        CUES,
        &el(
            CUE_POINT,
            &el(
                CUE_TRACK_POSITIONS,
                &[el(0xF7, &[1]), el(0x6666, SECRET)].concat(),
            ),
        ),
    );
    let file = [with_track(&[], &[]), cue].concat();
    // The cues sit after the segment here, so they are cut with what follows it.
    assert!(!contains(&cleaned(&file).unwrap(), SECRET));
}

#[test]
fn numbers_and_text_hold_nothing_past_their_size() {
    let long_number = el(PIXEL_WIDTH, &[0; 9]);
    assert_eq!(
        cleaned(&with_track(&el(VIDEO, &long_number), &[])),
        Err(AvError::Malformed)
    );
    let codec = el(CODEC_ID, &[b"V_VP9\0".as_slice(), SECRET].concat());
    assert_eq!(cleaned(&with_track(&codec, &[])), Err(AvError::Malformed));
}

#[test]
fn a_vorbis_codec_private_loses_its_comments_in_place() {
    let mut ident = b"\x01vorbis".to_vec();
    ident.resize(30, 0);
    let comment = [
        b"\x03vorbis\x04\0\0\0Lavf\x01\0\0\0\x13\0\0\0".as_slice(),
        SECRET,
        b"\x01",
    ]
    .concat();
    let private = [
        vec![2, 30, u8::try_from(comment.len()).unwrap()],
        ident,
        comment,
        b"\x05vorbis-setup".to_vec(),
    ]
    .concat();
    let extra = [el(CODEC_ID, b"A_VORBIS"), el(CODEC_PRIVATE, &private)].concat();
    let source = with_track(&extra, &[]);
    let out = cleaned(&source).unwrap();
    assert_eq!(out.len(), source.len());
    assert!(!contains(&out, SECRET) && !contains(&out, b"Lavf"));
    assert!(walked(&out).unwrap().clean);
}

#[test]
fn encrypted_content_and_two_blocks_in_a_group_are_refused() {
    let encrypted = el(
        CONTENT_ENCODINGS,
        &el(CONTENT_ENCODING, &el(CONTENT_ENCRYPTION, &[])),
    );
    assert_eq!(
        cleaned(&with_track(&encrypted, &[])),
        Err(AvError::Unsupported(UnsupportedMedia::Codec))
    );
    let group = el(
        BLOCK_GROUP,
        &[
            el(BLOCK, &block(1, FRAMES[0])),
            el(BLOCK, &block(1, FRAMES[1])),
        ]
        .concat(),
    );
    assert_eq!(cleaned(&with_track(&[], &group)), Err(AvError::Malformed));
}

#[test]
fn a_seek_to_a_voided_element_is_voided_whole() {
    let seek = el(
        SEEK,
        &[
            el(SEEK_ID, &TAGS.to_be_bytes()),
            el(VOID, &[0; 4]),
            el(SEEK_POSITION, &[0, 0]),
        ]
        .concat(),
    );
    let tracks = el(
        TRACKS,
        &el(
            TRACK_ENTRY,
            &[el(TRACK_NUMBER, &[1]), el(TRACK_TYPE, &[2])].concat(),
        ),
    );
    let cluster = el(CLUSTER, &el(SIMPLE_BLOCK, &block(1, FRAMES[0])));
    let file = [
        header(b"webm"),
        el(SEGMENT, &[el(SEEK_HEAD, &seek), tracks, cluster].concat()),
    ]
    .concat();
    let out = cleaned(&file).unwrap();
    assert!(!contains(&out, &TAGS.to_be_bytes()));
}

#[test]
fn a_repeated_codec_private_or_codec_id_is_refused_by_cleaning_and_verification() {
    let mut ident = b"\x01vorbis".to_vec();
    ident.resize(30, 0);
    let comment = [
        b"\x03vorbis\x04\0\0\0Lavf\x01\0\0\0\x13\0\0\0".as_slice(),
        SECRET,
        b"\x01",
    ]
    .concat();
    let private = [
        vec![2, 30, u8::try_from(comment.len()).unwrap()],
        ident,
        comment,
        b"\x05vorbis-setup".to_vec(),
    ]
    .concat();
    // An earlier CodecPrivate carrying the secret, then a clean-looking one.
    let twice = [
        el(CODEC_ID, b"A_VORBIS"),
        el(CODEC_PRIVATE, &private),
        el(CODEC_PRIVATE, &[0; 8]),
    ]
    .concat();
    let codec_twice = [
        el(CODEC_ID, b"A_OPUS"),
        el(CODEC_ID, b"A_VORBIS"),
        el(CODEC_PRIVATE, &private),
    ]
    .concat();
    for extra in [twice, codec_twice] {
        let file = with_track(&extra, &[]);
        assert_eq!(cleaned(&file), Err(AvError::Malformed));
        assert_eq!(walked(&file), Err(AvError::Malformed));
    }
}

#[test]
fn a_repeated_field_elsewhere_is_refused_too() {
    let video = el(
        VIDEO,
        &[el(PIXEL_WIDTH, &[64]), el(PIXEL_WIDTH, &[32])].concat(),
    );
    assert_eq!(cleaned(&with_track(&video, &[])), Err(AvError::Malformed));
    let types = [el(TRACK_TYPE, &[17])].concat();
    assert_eq!(cleaned(&with_track(&types, &[])), Err(AvError::Malformed));
}

#[test]
fn a_padded_codec_id_cannot_skip_the_comment_cleaning() {
    let blocks = [[4_u8 | 0x80, 0, 0, 19].as_slice(), SECRET].concat();
    let streaminfo = [[0_u8, 0, 0, 34].as_slice(), &[7; 34]].concat();
    let private = [b"fLaC".as_slice(), &streaminfo, &blocks].concat();
    for codec in [b"A_FLAC\0".as_slice(), b"A_FLACX"] {
        let extra = [el(CODEC_ID, codec), el(CODEC_PRIVATE, &private)].concat();
        assert_eq!(cleaned(&with_track(&extra, &[])), Err(AvError::Malformed));
    }
    let exact = [el(CODEC_ID, b"A_FLAC"), el(CODEC_PRIVATE, &private)].concat();
    assert!(!contains(
        &cleaned(&with_track(&exact, &[])).unwrap(),
        SECRET
    ));
}

#[test]
fn a_theora_codec_private_loses_its_comments_in_place() {
    let mut ident = b"\x80theora".to_vec();
    ident.resize(42, 0);
    let comment = [
        b"\x81theora\x04\0\0\0Lavf\x01\0\0\0\x13\0\0\0".as_slice(),
        SECRET,
    ]
    .concat();
    let private = [
        vec![2, 42, u8::try_from(comment.len()).unwrap()],
        ident,
        comment,
        b"\x82theora-setup".to_vec(),
    ]
    .concat();
    let extra = [el(CODEC_ID, b"V_THEORA"), el(CODEC_PRIVATE, &private)].concat();
    let source = with_track(&extra, &[]);
    let out = cleaned(&source).unwrap();
    assert_eq!(out.len(), source.len());
    assert!(!contains(&out, SECRET) && !contains(&out, b"Lavf"));
    assert!(walked(&out).unwrap().clean);
}
