//! `ffprobe` output captured from real files (technical fields only): an Android camera clip, an
//! iPhone HLG MOV, a 1440p60 game replay with Opus, that Android clip with a 90° display matrix,
//! a 10-bit PQ clip with two audio streams, an M4A with cover art, and a `WebM`.

use super::*;

fn json(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/ffmpeg/testdata")
        .join(name);
    std::fs::read(path).unwrap()
}

fn video(probed: &Probed) -> VideoFacts {
    probed.facts.video.unwrap()
}

#[test]
fn an_android_camera_clip() {
    let probed = parse(&json("android.json"), 21_603_933).unwrap();
    let video = video(&probed);
    assert_eq!(probed.facts.container, ProbedContainer::Mp4);
    assert_eq!(probed.facts.duration_us, 17_188_856);
    assert_eq!(video.codec, VideoCoding::H264);
    assert_eq!((video.display_width, video.display_height), (1440, 1080));
    assert_eq!(
        (video.bit_depth, video.chroma, video.hdr),
        (8, Chroma::Yuv420, false)
    );
    // Its average (28.10) and base (28.08) rates agree within the hint's margin: the header
    // alone doesn't call it variable. Encodes pass frame timing through either way.
    assert!(!video.variable_frame_rate);
    assert_eq!(video.frame_rate.map(FrameRate::millihertz), Some(28_099));
    assert_eq!(probed.facts.audio.len(), 1);
    assert_eq!(probed.facts.audio[0].codec, AudioCoding::Aac);
    assert_eq!(probed.facts.other_streams, 0);
    assert_eq!(probed.video_index, Some(0));
}

#[test]
fn a_rotated_clip_is_shown_turned() {
    let video = video(&parse(&json("rotated.json"), 1).unwrap());
    assert_eq!((video.width, video.height), (1440, 1080));
    assert_eq!((video.display_width, video.display_height), (1080, 1440));
    assert_eq!(video.rotation_degrees, 270);
    assert_eq!(video.short_side(), 1080);
}

#[test]
fn an_iphone_hlg_clip_is_eight_bit_hdr() {
    let video = video(&parse(&json("iphone-hlg.json"), 1).unwrap());
    assert!(video.hdr);
    assert_eq!(video.bit_depth, 8);
}

#[test]
fn a_game_replay_is_sixty_frames_with_opus() {
    let probed = parse(&json("replay.json"), 1).unwrap();
    let video = video(&probed);
    assert_eq!((video.display_width, video.display_height), (2560, 1440));
    assert_eq!(probed.facts.audio[0].codec, AudioCoding::Opus);
}

#[test]
fn ten_bits_and_two_audio_streams_are_read() {
    let probed = parse(&json("tenbit-multiaudio.json"), 1).unwrap();
    let video = video(&probed);
    // Its muxer wrote no colour box, so no transfer: 10 bits is what a re-encode refuses.
    assert_eq!(video.bit_depth, 10);
    assert!(!video.hdr);
    assert_eq!(probed.facts.audio.len(), 2);
}

#[test]
fn cover_art_is_not_the_video() {
    let probed = parse(&json("m4a-cover.json"), 1).unwrap();
    assert_eq!(probed.facts.video, None);
    assert_eq!(
        probed.facts.other_streams, 0,
        "cover art is not a dropped stream"
    );
    assert_eq!(probed.facts.audio.len(), 1);
}

#[test]
fn webm_is_matroska() {
    let probed = parse(&json("webm.json"), 1).unwrap();
    assert_eq!(probed.facts.container, ProbedContainer::Matroska);
    assert_eq!(video(&probed).codec, VideoCoding::Vp9);
}

#[test]
fn hostile_or_empty_output_is_refused() {
    assert_eq!(parse(b"not json", 1).err(), Some(ProbeError::Unreadable));
    assert_eq!(
        parse(br#"{"format":{"duration":"0"},"streams":[]}"#, 1).err(),
        Some(ProbeError::NoDuration)
    );
    assert_eq!(
        parse(br#"{"format":{"duration":"NaN"},"streams":[]}"#, 1).err(),
        Some(ProbeError::NoDuration)
    );
    let odd = br#"{"format":{"duration":"2"},"streams":[{"index":0,"codec_type":"video",
        "width":64,"height":48,"avg_frame_rate":"0/0","r_frame_rate":"-1/0",
        "sample_aspect_ratio":"0:1"}]}"#;
    let video = video(&parse(odd, 1).unwrap());
    assert_eq!(video.frame_rate, None);
    assert_eq!((video.display_width, video.display_height), (64, 48));
}

#[test]
fn keyframes_are_read_from_packet_flags_from_the_start_time() {
    let packets = b"0.045000,K__\n0.078000,___\n1.077000,K_\n1.077000,K_\nbad,K__\n2.1,__D\n";
    assert_eq!(keyframes(packets, 0.045).unwrap(), vec![0, 1_032_000]);
}

#[test]
fn too_many_keyframes_are_refused() {
    let mut packets = Vec::new();
    for index in 0..=MAX_KEYFRAMES {
        packets.extend_from_slice(format!("{index}.0,K__\n").as_bytes());
    }
    assert_eq!(keyframes(&packets, 0.0), Err(ProbeError::TooManyKeyframes));
}

#[test]
fn keyframes_an_edit_list_discards_are_not_entry_points() {
    // An earlier lossless cut: the pre-roll keyframe is discarded and before zero.
    let listing = b"-0.200000,KD_\n0.000000,__\n2.000000,K__\n";
    assert_eq!(keyframes(listing, 0.0), Ok(vec![2_000_000]));
}
