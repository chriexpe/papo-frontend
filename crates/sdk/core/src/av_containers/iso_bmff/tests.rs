//! Neutralizing synthetic movies: one video track, one timed-metadata track, user data, times,
//! a compressor name and bytes hidden between chunks, each checked in the result's own bytes.

use super::*;
use std::io::Cursor;

const SECRET: &[u8] = b"GPS-SECRET-48.8584N";
const TIME: [u8; 4] = [0xDE, 0xAD, 0xBE, 0xEF];

fn bx(kind: [u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut bytes = u32::try_from(payload.len() + 8)
        .unwrap()
        .to_be_bytes()
        .to_vec();
    bytes.extend_from_slice(&kind);
    bytes.extend_from_slice(payload);
    bytes
}

fn full(kind: [u8; 4], payload: &[u8]) -> Vec<u8> {
    bx(kind, &[&[0, 0, 0, 0][..], payload].concat())
}

fn words(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_be_bytes())
        .collect()
}

/// A header with creation and modification times set, then `rest` zero bytes.
fn timed(kind: [u8; 4], rest: usize) -> Vec<u8> {
    full(kind, &[&TIME[..], &TIME, &vec![0; rest]].concat())
}

/// The default video entry's children: a codec configuration and a `uuid` box.
fn default_children() -> Vec<u8> {
    [
        bx(*b"avcC", &[1, 2, 3]),
        bx(*b"uuid", &[b"0123456789abcdef".as_slice(), SECRET].concat()),
    ]
    .concat()
}

fn sample_entry(handler: [u8; 4], children: &[u8]) -> Vec<u8> {
    if &handler == b"vide" {
        let mut fixed = vec![0_u8; 78];
        fixed[12..16].copy_from_slice(b"appl");
        fixed[42..42 + SECRET.len()].copy_from_slice(SECRET);
        bx(*b"avc1", &[fixed, children.to_vec()].concat())
    } else {
        bx(*b"mebx", SECRET)
    }
}

fn track(handler: [u8; 4], offset: u32, sizes: &[u32]) -> Vec<u8> {
    let dref = full(
        *b"dref",
        &[words(&[1]), bx(*b"url ", &[0, 0, 0, 1])].concat(),
    );
    track_with(handler, offset, sizes, &dref)
}

fn track_with(handler: [u8; 4], offset: u32, sizes: &[u32], dref: &[u8]) -> Vec<u8> {
    track_built(handler, offset, sizes, dref, &default_children(), &[])
}

/// A track whose video entry holds `children` and whose sample table also holds `extra`.
fn track_built(
    handler: [u8; 4],
    offset: u32,
    sizes: &[u32],
    dref: &[u8],
    children: &[u8],
    extra: &[u8],
) -> Vec<u8> {
    let count = u32::try_from(sizes.len()).unwrap();
    let hdlr = full(
        *b"hdlr",
        &[&[0; 4][..], &handler, &[0; 12], SECRET].concat(),
    );
    let stbl = bx(
        *b"stbl",
        &[
            full(
                *b"stsd",
                &[words(&[1]), sample_entry(handler, children)].concat(),
            ),
            full(*b"stts", &words(&[0])),
            extra.to_vec(),
            full(*b"stsc", &words(&[1, 1, count, 1])),
            full(*b"stsz", &[words(&[0, count]), words(sizes)].concat()),
            full(*b"stco", &words(&[1, offset])),
        ]
        .concat(),
    );
    let dinf = bx(*b"dinf", dref);
    let minf = bx(*b"minf", &[full(*b"vmhd", &[0; 8]), dinf, stbl].concat());
    let mdia = bx(*b"mdia", &[timed(*b"mdhd", 12), hdlr, minf].concat());
    bx(
        *b"trak",
        &[timed(*b"tkhd", 72), bx(*b"tref", &words(&[12, 1, 2])), mdia].concat(),
    )
}

/// The video samples, the secret hidden after them, then the metadata sample.
const VIDEO: [&[u8]; 2] = [b"video-sample-one", b"video-sample-two!"];

/// `ftyp`, `moov`, `mdat` and `trailer` after them.
fn movie(trailer: &[u8]) -> Vec<u8> {
    let ftyp = bx(*b"ftyp", b"isom\0\0\x02\0isomavc1");
    let build = |offset: u32| {
        let video_sizes: Vec<u32> = VIDEO
            .iter()
            .map(|sample| u32::try_from(sample.len()).unwrap())
            .collect();
        let video_bytes: u32 = video_sizes.iter().sum();
        let meta_at = offset + video_bytes + u32::try_from(SECRET.len()).unwrap();
        bx(
            *b"moov",
            &[
                timed(*b"mvhd", 88),
                track(*b"vide", offset, &video_sizes),
                track(*b"meta", meta_at, &[u32::try_from(SECRET.len()).unwrap()]),
                bx(*b"udta", &bx(*b"\xa9xyz", SECRET)),
            ]
            .concat(),
        )
    };
    let moov_length = build(0).len();
    let mdat_payload = u32::try_from(ftyp.len() + moov_length + 8).unwrap();
    let mdat = bx(
        *b"mdat",
        &[VIDEO.concat(), SECRET.to_vec(), SECRET.to_vec()].concat(),
    );
    [ftyp, build(mdat_payload), mdat, trailer.to_vec()].concat()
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
fn identity_boxes_data_tracks_times_and_hidden_bytes_are_neutralized_in_place() {
    let file = movie(b"");
    assert!(!walked(&file).unwrap().clean);
    let out = cleaned(&file).unwrap();
    assert_eq!(out.len(), file.len(), "offsets never move");
    assert!(!contains(&out, SECRET));
    assert!(!contains(&out, &TIME));
    for sample in VIDEO {
        let at = file
            .windows(sample.len())
            .rposition(|window| window == sample)
            .unwrap();
        assert_eq!(
            &out[at..at + sample.len()],
            sample,
            "media bytes stay where they were"
        );
    }
    assert!(
        contains(&out, b"avcC\x01\x02\x03"),
        "codec configuration kept"
    );
    assert!(!contains(&out, b"udta") && !contains(&out, b"mebx") && !contains(&out, b"tref"));
    assert!(
        !contains(&out, b"appl"),
        "the encoder's vendor code is zeroed"
    );
    assert!(walked(&out).unwrap().clean);
    assert_eq!(cleaned(&out).unwrap(), out);
}

#[test]
fn trailing_data_after_the_last_box_is_cut() {
    let file = movie(&[b"\x00\x01SEFH".as_slice(), SECRET].concat());
    let out = cleaned(&file).unwrap();
    assert_eq!(out, cleaned(&movie(b"")).unwrap());
}

#[test]
fn fragmented_files_are_refused() {
    let ftyp = bx(*b"ftyp", b"iso6\0\0\0\0");
    let mvex = bx(*b"moov", &[timed(*b"mvhd", 88), bx(*b"mvex", &[])].concat());
    let fragmented = Err(AvError::Unsupported(UnsupportedMedia::Fragmented));
    assert_eq!(cleaned(&[ftyp.clone(), mvex].concat()), fragmented);
    assert_eq!(cleaned(&[ftyp, bx(*b"moof", &[])].concat()), fragmented);
}

#[test]
fn chunks_outside_the_media_data_or_external_references_are_refused() {
    let ftyp = bx(*b"ftyp", b"isom\0\0\x02\0");
    let outside = bx(
        *b"moov",
        &[timed(*b"mvhd", 88), track(*b"vide", 4, &[4])].concat(),
    );
    let mdat = bx(*b"mdat", b"abcd");
    assert_eq!(
        cleaned(&[ftyp.clone(), outside, mdat].concat()),
        Err(AvError::Malformed)
    );
    let mut external = movie(b"");
    let flag = external
        .windows(4)
        .position(|window| window == b"url ")
        .unwrap()
        + 7;
    external[flag] = 0;
    assert_eq!(
        cleaned(&external),
        Err(AvError::Unsupported(UnsupportedMedia::Container))
    );
}

#[test]
fn a_movie_without_samples_is_empty() {
    let ftyp = bx(*b"ftyp", b"isom\0\0\x02\0");
    let moov = bx(*b"moov", &timed(*b"mvhd", 88));
    assert_eq!(cleaned(&[ftyp, moov].concat()), Err(AvError::Empty));
}

#[test]
fn a_data_reference_too_short_for_its_flags_is_malformed_not_a_panic() {
    let ftyp = bx(*b"ftyp", b"isom\0\0\x02\0");
    let short = full(*b"dref", &[words(&[1]), bx(*b"url ", &[0, 0])].concat());
    let moov = bx(
        *b"moov",
        &[timed(*b"mvhd", 88), track_with(*b"vide", 0, &[4], &short)].concat(),
    );
    let mdat = bx(*b"mdat", b"abcd");
    assert_eq!(
        cleaned(&[ftyp, moov, mdat].concat()),
        Err(AvError::Malformed)
    );
}

/// The movie with `edit` applied to its bytes first.
fn altered(edit: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut file = movie(b"");
    edit(&mut file);
    file
}

/// Replaces the first `from` in `file` with `to`, which has the same length.
fn swap(file: &mut [u8], from: &[u8], to: &[u8]) {
    let at = file
        .windows(from.len())
        .position(|window| window == from)
        .unwrap();
    file[at..at + to.len()].copy_from_slice(to);
}

#[test]
fn the_quicktime_manufacturer_in_a_handler_is_zeroed() {
    let file = altered(|file| {
        let at = file
            .windows(4)
            .position(|window| window == b"vide")
            .unwrap();
        file[at + 4..at + 8].copy_from_slice(b"appl");
    });
    assert!(!contains(&cleaned(&file).unwrap(), b"appl"));
}

#[test]
fn an_unknown_codec_box_is_refused_not_dropped() {
    let file = altered(|file| swap(file, b"avcC", b"zzzC"));
    assert_eq!(
        cleaned(&file),
        Err(AvError::Unsupported(UnsupportedMedia::Codec))
    );
}

#[test]
fn a_header_with_bytes_after_its_fields_is_refused() {
    let ftyp = bx(*b"ftyp", b"isom\0\0\x02\0");
    let long = bx(
        *b"moov",
        &[timed(*b"mvhd", 88 + 4), track(*b"vide", 0, &[4])].concat(),
    );
    assert_eq!(
        cleaned(&[ftyp, long, bx(*b"mdat", b"abcd")].concat()),
        Err(AvError::Malformed)
    );
}

#[test]
fn only_one_file_type_box_at_the_start_is_kept() {
    let file = movie(b"");
    let mut late = file.clone();
    late.extend(bx(*b"ftyp", &[b"isom".as_slice(), SECRET, b"x"].concat()));
    let out = cleaned(&late).unwrap();
    assert!(!contains(&out, SECRET) && !contains(&out[8..], b"ftyp"));
    let mut long = file;
    long.splice(0..8, bx(*b"ftyp", &[0; 200])[..8].to_vec());
    assert!(cleaned(&long).is_err());
}

#[test]
fn many_constant_size_samples_are_refused_without_walking_them() {
    // A track claiming 2^24 samples of one byte in one chunk, with no table to back it.
    let ftyp = bx(*b"ftyp", b"isom\0\0\x02\0");
    let hdlr = full(*b"hdlr", &[&[0; 4][..], b"vide", &[0; 12]].concat());
    let count = 1_u32 << 24;
    let stbl = bx(
        *b"stbl",
        &[
            full(*b"stsd", &words(&[0])),
            full(*b"stsc", &words(&[1, 1, count, 1])),
            full(*b"stsz", &words(&[1, count])),
            full(*b"stco", &words(&[1, 0])),
        ]
        .concat(),
    );
    let mdia = bx(
        *b"mdia",
        &[timed(*b"mdhd", 12), hdlr, bx(*b"minf", &stbl)].concat(),
    );
    let moov = bx(
        *b"moov",
        &[timed(*b"mvhd", 88), bx(*b"trak", &mdia)].concat(),
    );
    assert_eq!(
        cleaned(&[ftyp, moov, bx(*b"mdat", b"abcd")].concat()),
        Err(AvError::Malformed)
    );
}

/// A movie with one video track built from `children` and `extra`, its samples in `mdat`.
fn single(children: &[u8], extra: &[u8]) -> Vec<u8> {
    let ftyp = bx(*b"ftyp", b"isom\0\0\x02\0");
    let dref = full(
        *b"dref",
        &[words(&[1]), bx(*b"url ", &[0, 0, 0, 1])].concat(),
    );
    let sizes: Vec<u32> = VIDEO
        .iter()
        .map(|sample| u32::try_from(sample.len()).unwrap())
        .collect();
    let build = |offset: u32| {
        bx(
            *b"moov",
            &[
                timed(*b"mvhd", 88),
                track_built(*b"vide", offset, &sizes, &dref, children, extra),
            ]
            .concat(),
        )
    };
    let offset = u32::try_from(ftyp.len() + build(0).len() + 8).unwrap();
    [ftyp, build(offset), bx(*b"mdat", &VIDEO.concat())].concat()
}

#[test]
fn the_single_track_builder_makes_a_clean_movie() {
    let out = cleaned(&single(&default_children(), &[])).unwrap();
    assert!(walked(&out).unwrap().clean);
}

#[test]
fn a_second_sample_table_of_a_kind_is_refused() {
    let hidden = full(*b"stsz", &[words(&[1, 0]), SECRET.to_vec()].concat());
    assert_eq!(
        cleaned(&single(&default_children(), &hidden)),
        Err(AvError::Malformed)
    );
    let offsets = full(*b"co64", &[words(&[1, 0, 0])].concat());
    assert_eq!(
        cleaned(&single(&default_children(), &offsets)),
        Err(AvError::Malformed)
    );
}

#[test]
fn a_bitrate_box_is_kept_only_at_its_own_length() {
    let exact = [default_children(), bx(*b"btrt", &[0; 12])].concat();
    assert!(cleaned(&single(&exact, &[])).is_ok());
    let padded = [
        default_children(),
        bx(*b"btrt", &[&[0; 12][..], SECRET].concat()),
    ]
    .concat();
    assert_eq!(cleaned(&single(&padded, &[])), Err(AvError::Malformed));
}

#[test]
fn a_3gpp_codec_configuration_keeps_its_fields_and_loses_its_vendor() {
    let children = [
        bx(*b"d263", b"appl\x00\x0a\x00"),
        bx(*b"damr", b"appl\x00\x81\xff\x00\x01"),
    ]
    .concat();
    let out = cleaned(&single(&children, &[])).unwrap();
    assert!(!contains(&out, b"appl"));
    assert!(contains(&out, b"d263\0\0\0\0\x00\x0a\x00"));
    let long = bx(*b"damr", b"appl\x00\x81\xff\x00\x01extra");
    assert_eq!(cleaned(&single(&long, &[])), Err(AvError::Malformed));
}

#[test]
fn a_uuid_data_reference_is_refused() {
    let ftyp = bx(*b"ftyp", b"isom\0\0\x02\0");
    let dref = full(
        *b"dref",
        &[
            words(&[1]),
            bx(
                *b"uuid",
                &[b"0123456789abcdef".as_slice(), &[0, 0, 0, 1]].concat(),
            ),
        ]
        .concat(),
    );
    let moov = bx(
        *b"moov",
        &[timed(*b"mvhd", 88), track_with(*b"vide", 0, &[4], &dref)].concat(),
    );
    assert_eq!(
        cleaned(&[ftyp, moov, bx(*b"mdat", b"abcd")].concat()),
        Err(AvError::Malformed)
    );
}
