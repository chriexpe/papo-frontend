//! End-to-end checks on small files made by real encoders (`FFmpeg`'s muxers, and `GStreamer`'s
//! `opusenc ! oggmux`, the voice recorder's own pipeline), each with a planted sentinel standing
//! for location and device data. They check the walkers against framing this code did not write.

use super::*;
use std::io::Cursor;

const SECRET: &[u8] = b"GPS-SECRET-48.8584N";

fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/av_containers/testdata")
        .join(name);
    std::fs::read(path).unwrap()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// Recognises, cleans and verifies `bytes`, returning the cleaned file.
fn round_trip(bytes: &[u8], expected: MediaContainer) -> Vec<u8> {
    let mut src = Cursor::new(bytes.to_vec());
    assert_eq!(recognise(&mut src), Ok(Some(expected)));
    assert_eq!(
        inspect(&mut src).map(|info| info.map(|info| info.container)),
        Ok(Some(expected))
    );
    assert_eq!(
        verify(expected, &mut src, Check::Privacy),
        Err(AvError::NotClean),
        "the source must fail the privacy check"
    );
    assert_eq!(verify(expected, &mut src, Check::Structure), Ok(()));
    let mut out = Vec::new();
    clean(expected, &mut src, &mut out).unwrap();
    let mut cleaned = Cursor::new(out.clone());
    assert_eq!(verify(expected, &mut cleaned, Check::Privacy), Ok(()));
    let mut again = Vec::new();
    clean(expected, &mut cleaned, &mut again).unwrap();
    assert_eq!(again, out, "cleaning is idempotent");
    assert!(!contains(&out, SECRET));
    out
}

#[test]
fn real_opus_vorbis_and_ogg_flac_are_cleaned() {
    let opus = round_trip(&fixture("opus-tagged.ogg"), MediaContainer::Ogg);
    assert!(!contains(&opus, b"Lavf") && !contains(&opus, b"opusenc"));
    let vorbis = round_trip(&fixture("vorbis-tagged.ogg"), MediaContainer::Ogg);
    assert!(!contains(&vorbis, b"Lavf"));
    round_trip(&fixture("flac-tagged.oga"), MediaContainer::Ogg);
}

#[test]
fn a_recording_loses_its_encoder_vendor() {
    let source = fixture("recorder-opus.ogg");
    assert!(contains(&source, b"GStreamer"));
    let mut src = Cursor::new(source);
    let mut out = Vec::new();
    clean(MediaContainer::Ogg, &mut src, &mut out).unwrap();
    assert!(!contains(&out, b"GStreamer") && !contains(&out, b"audiotest"));
    assert_eq!(
        verify(MediaContainer::Ogg, &mut Cursor::new(out), Check::Privacy),
        Ok(())
    );
}

#[test]
fn real_flac_loses_its_picture_comments_and_padding() {
    let source = fixture("tagged.flac");
    let out = round_trip(&source, MediaContainer::Flac);
    assert!(!contains(&out, b"image/png"));
    assert!(out.len() < source.len() / 2);
}

#[test]
fn real_mp3_loses_both_id3_tags_and_keeps_its_frames() {
    let source = fixture("tagged.mp3");
    let out = round_trip(&source, MediaContainer::Mp3);
    assert!(!out.starts_with(b"ID3") && !contains(&out, b"TAG"));
    assert!(contains(&source, &out), "the frames are copied unchanged");
}

#[test]
fn real_wav_loses_its_list_and_bext_chunks_and_keeps_its_samples() {
    let source = fixture("tagged.wav");
    let out = round_trip(&source, MediaContainer::Wav);
    assert!(!contains(&out, b"LIST") && !contains(&out, b"bext"));
    let data = out.windows(4).position(|window| window == b"data").unwrap();
    assert!(contains(&source, &out[data..]));
}

#[test]
fn an_unknown_file_is_left_alone() {
    let mut src = Cursor::new(b"%PDF-1.7 a document".to_vec());
    assert_eq!(recognise(&mut src), Ok(None));
    assert_eq!(inspect(&mut src), Ok(None));
}
