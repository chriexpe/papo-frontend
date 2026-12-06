//! Checking an export's output before it is handed to the SDK, which then verifies its structure
//! and, when anonymized, its keep-list: that it holds what was asked (as long as the range, with
//! video and every audio stream the source had), that no edit list hides frames or samples
//! outside the range (the packets a player shows are every packet the file holds), and that its
//! first seconds decode, so a copy cut on a keyframe flag that was not a clean entry point is
//! caught rather than sent.

use papo_sdk::{EncodeSettings, MediaFacts, TrimRange};

/// How far an output's length may stray from the range asked, in microseconds, at least: a copy
/// keeps whole frames and audio packets at both ends.
const LENGTH_SLACK_US: u64 = 400_000;
/// A copy's first video frame may come this late, in microseconds, at least (its B-frame delay).
const FIRST_FRAME_SLACK_US: u64 = 200_000;
/// How many frames a copy's ends may stray by: a reorder delay of up to four frames at each.
const SLACK_FRAMES: u64 = 4;

/// The slack an output's length and first frame get: the floors above, or [`SLACK_FRAMES`]
/// frames of the source (a 10 fps screen recording's B-frames delay it 400 ms), in
/// microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Slack {
    length_us: u64,
    first_frame_us: u64,
}

impl Slack {
    /// The slack for a source with these facts.
    pub(super) fn for_source(source: &MediaFacts) -> Self {
        let frames_us = source
            .video
            .as_ref()
            .and_then(|video| video.frame_rate)
            .map_or(0, |rate| {
                (u64::from(rate.denominator) * 1_000_000 * SLACK_FRAMES)
                    / u64::from(rate.numerator.max(1))
            });
        Self {
            length_us: LENGTH_SLACK_US.max(frames_us.saturating_mul(2)),
            first_frame_us: FIRST_FRAME_SLACK_US.max(frames_us),
        }
    }
}

/// Why an output failed its check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mismatch {
    /// Its length is not the range's.
    Length,
    /// A video or audio stream of the source is missing.
    Streams,
    /// An edit list hides whole packets.
    Hidden,
    /// Its first video frame is not at its start.
    LateStart,
    /// A packet is discarded by an edit list, or comes before the start: a player hides it.
    Discarded,
    /// More frames a second than the encode was held to.
    FrameRate,
    /// Not the shorter side the encode scaled to.
    Size,
}

/// How far over its cap an output's average frame rate may read, in thousandths: a capped
/// variable-rate recording averages at or under it, and rounding adds a little.
const FRAME_RATE_SLACK_PERMILLE: u64 = 1_030;
/// One frame over the output's length, in millihertz × 1000: an MP4's last frame keeps the
/// source's interval, so a short capped clip averages a frame high (0.5 s of 60 → 30 reads 31).
fn one_frame_millihertz(output: &MediaFacts) -> u64 {
    1_000_000_000_000 / output.duration_us.max(1)
}

/// How far a scaled side may be from the one asked, in pixels: kept even for 4:2:0.
const SIDE_SLACK_PX: u32 = 2;

/// A re-encode's output against what it was asked for: its frame rate at most the cap, and its
/// shorter side the one scaled to.
pub(super) fn planned(output: &MediaFacts, settings: &EncodeSettings) -> Result<(), Mismatch> {
    let Some(video) = output.video.as_ref() else {
        return Err(Mismatch::Streams);
    };
    if let (Some(cap), Some(rate)) = (settings.frame_rate, video.frame_rate)
        && rate.millihertz() * 1_000
            > cap.rate.millihertz() * FRAME_RATE_SLACK_PERMILLE + one_frame_millihertz(output)
    {
        return Err(Mismatch::FrameRate);
    }
    if let Some(side) = settings.short_side
        && video.short_side().abs_diff(side) > SIDE_SLACK_PX
    {
        return Err(Mismatch::Size);
    }
    Ok(())
}

/// The output's facts against the source's and the range asked.
pub(super) fn compare(
    source: &MediaFacts,
    output: &MediaFacts,
    range: Option<TrimRange>,
) -> Result<(), Mismatch> {
    let wanted = range.map_or(source.duration_us, |range| {
        range.end_us.saturating_sub(range.start_us)
    });
    if output.duration_us.abs_diff(wanted) > Slack::for_source(source).length_us {
        return Err(Mismatch::Length);
    }
    if source.video.is_some() != output.video.is_some() || output.audio.len() != source.audio.len()
    {
        return Err(Mismatch::Streams);
    }
    Ok(())
}

/// Packet listings read with the edit lists applied and ignored (`codec_type,pts_time,flags`):
/// nothing is hidden when their counts match, no packet is discarded (`D`) or comes before the
/// start, and the first video frame comes within `slack`. Returns how long the output's first
/// packet comes before its first video frame (a copy's audio lead), in microseconds.
pub(super) fn hidden(shown: &[u8], stored: &[u8], slack: Slack) -> Result<u64, Mismatch> {
    let shown = count(shown);
    let stored = count(stored);
    if shown.packets != stored.packets {
        return Err(Mismatch::Hidden);
    }
    if shown.discarded {
        return Err(Mismatch::Discarded);
    }
    let (first_video, first_any) = (shown.first_video, shown.first_any);
    if first_video.is_some_and(|first| first > slack.first_frame_us) {
        return Err(Mismatch::LateStart);
    }
    Ok(match (first_video, first_any) {
        (Some(video), Some(any)) => video.saturating_sub(any),
        _ => 0,
    })
}

/// What a packet listing holds.
struct Listing {
    packets: usize,
    /// A packet flagged discarded, or timed before zero.
    discarded: bool,
    /// The first video packet's and the first packet's times, in microseconds.
    first_video: Option<u64>,
    first_any: Option<u64>,
}

/// Packets in `ffprobe -show_entries packet=codec_type,pts_time,flags -of csv=p=0` output.
fn count(listing: &[u8]) -> Listing {
    let mut counted = Listing {
        packets: 0,
        discarded: false,
        first_video: None,
        first_any: None,
    };
    for line in listing.split(|byte| *byte == b'\n') {
        let Ok(line) = std::str::from_utf8(line) else {
            continue;
        };
        let mut fields = line.trim().split(',');
        let (Some(kind), Some(time)) = (fields.next(), fields.next()) else {
            continue;
        };
        counted.packets += 1;
        let flagged = fields.next().is_some_and(|flags| flags.contains('D'));
        let Ok(seconds) = time.parse::<f64>() else {
            continue;
        };
        if !seconds.is_finite() {
            continue;
        }
        // Hidden: a video frame discarded or before zero (beyond rounding); audio further
        // before zero than an encoder's priming (AAC's first packet sits at -21 ms, discarded).
        let hidden = if kind == "video" {
            flagged || seconds < -NEGATIVE_ROUNDING_S
        } else {
            (flagged || seconds < 0.0) && seconds < -AUDIO_PRIMING_S
        };
        counted.discarded |= hidden;
        let micros = micros(seconds.max(0.0));
        counted.first_any = Some(counted.first_any.map_or(micros, |first| first.min(micros)));
        if kind == "video" {
            counted.first_video = Some(
                counted
                    .first_video
                    .map_or(micros, |first| first.min(micros)),
            );
        }
    }
    counted
}

/// How far below zero a packet's time may read from rounding alone, in seconds.
const NEGATIVE_ROUNDING_S: f64 = 0.000_5;
/// How far before zero an audio stream's priming may start, in seconds: one AAC frame (1024
/// samples) down to about 10 kHz.
const AUDIO_PRIMING_S: f64 = 0.1;

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a finite, non-negative number of seconds, clamped"
)]
fn micros(seconds: f64) -> u64 {
    (seconds * 1_000_000.0).round().clamp(0.0, 1.8e19) as u64
}

#[cfg(test)]
mod tests {
    //! The checks on listings shaped like `ffprobe`'s.

    use super::*;
    use papo_sdk::{AudioCoding, AudioFacts, ProbedContainer, VideoCoding, VideoFacts};

    fn facts(duration_us: u64, audio: usize) -> MediaFacts {
        let mut facts = MediaFacts::new(ProbedContainer::Mp4, duration_us, 1);
        facts.video = Some(VideoFacts::new(VideoCoding::H264, 64, 48));
        facts.audio = vec![AudioFacts::new(AudioCoding::Aac, 2, 48_000); audio];
        facts
    }

    #[test]
    fn an_output_of_the_range_with_every_stream_passes() {
        let range = TrimRange {
            start_us: 3_096_100,
            end_us: 9_000_000,
        };
        assert_eq!(
            compare(&facts(17_000_000, 2), &facts(5_953_022, 2), Some(range)),
            Ok(())
        );
        assert_eq!(
            compare(&facts(17_000_000, 2), &facts(8_000_000, 2), Some(range)),
            Err(Mismatch::Length)
        );
        assert_eq!(
            compare(&facts(17_000_000, 2), &facts(5_900_000, 1), Some(range)),
            Err(Mismatch::Streams),
            "an audio stream dropped"
        );
    }

    #[test]
    fn hidden_packets_or_a_late_first_frame_fail() {
        let slack = Slack::for_source(&facts(1_000_000, 1));
        let stored = b"video,0.000000,K__\nvideo,0.033,___\naudio,0.0,K__\naudio,0.021,K__\n";
        assert_eq!(hidden(stored, stored, slack), Ok(0));
        let leading = b"video,0.072786,K__\naudio,0.0,K__\n";
        assert_eq!(
            hidden(leading, leading, slack),
            Ok(72_786),
            "a copy's audio lead"
        );
        let shown = b"video,0.033,___\naudio,0.0,K__\naudio,0.021,K__\n";
        assert_eq!(hidden(shown, stored, slack), Err(Mismatch::Hidden));
        let late = b"video,1.5,K__\naudio,0.0,K__\n";
        assert_eq!(hidden(late, late, slack), Err(Mismatch::LateStart));
    }

    #[test]
    fn a_discarded_frame_fails_but_an_encoders_audio_priming_passes() {
        let slack = Slack::for_source(&facts(1_000_000, 1));
        // AAC's priming packet, as every encode writes it.
        let primed = b"audio,-0.021333,KD_\nvideo,0.0,K__\naudio,0.0,K__\n";
        assert_eq!(hidden(primed, primed, slack), Ok(0));
        // A pre-roll an edit list hides, counted alike either way.
        let preroll = b"video,-0.2,KD_\nvideo,0.0,___\naudio,0.0,K__\n";
        assert_eq!(hidden(preroll, preroll, slack), Err(Mismatch::Discarded));
        let early_audio = b"audio,-0.5,KD_\nvideo,0.0,K__\naudio,0.0,K__\n";
        assert_eq!(
            hidden(early_audio, early_audio, slack),
            Err(Mismatch::Discarded)
        );
    }

    #[test]
    fn an_encode_over_its_frame_cap_or_at_another_size_fails() {
        let mut output = facts(4_000_000, 1);
        if let Some(video) = output.video.as_mut() {
            (video.display_width, video.display_height) = (1920, 1080);
            video.frame_rate = papo_sdk::FrameRate::new(60, 1);
        }
        let cap = papo_sdk::FrameCap::new(papo_sdk::FrameRate::new(60, 2).unwrap(), 25_000);
        let settings = |side| {
            EncodeSettings::new(papo_sdk::VideoRate::Quality { crf: 24 }, side, 128_000)
                .at_most(cap)
        };
        assert_eq!(planned(&output, &settings(None)), Err(Mismatch::FrameRate));
        if let Some(video) = output.video.as_mut() {
            video.frame_rate = papo_sdk::FrameRate::new(30, 1);
        }
        assert_eq!(planned(&output, &settings(Some(1080))), Ok(()));
        assert_eq!(planned(&output, &settings(Some(720))), Err(Mismatch::Size));
    }

    #[test]
    fn a_short_capped_clip_may_average_one_frame_high() {
        // Half a second of 60 → 30: 15 frames, the last keeping 1/60 s, read as 31.03.
        let mut output = facts(483_333, 1);
        if let Some(video) = output.video.as_mut() {
            video.frame_rate = papo_sdk::FrameRate::new(900, 29);
        }
        let cap = papo_sdk::FrameCap::new(papo_sdk::FrameRate::new(60, 2).unwrap(), 25_000);
        let settings = EncodeSettings::new(papo_sdk::VideoRate::Quality { crf: 24 }, None, 128_000)
            .at_most(cap);
        assert_eq!(planned(&output, &settings), Ok(()));
    }

    #[test]
    fn slack_grows_with_a_low_frame_rate() {
        let mut ten_fps = facts(4_000_000, 1);
        if let Some(video) = ten_fps.video.as_mut() {
            video.frame_rate = papo_sdk::FrameRate::new(10, 1);
        }
        let range = TrimRange {
            start_us: 0,
            end_us: 4_000_000,
        };
        // A 10 fps copy with three B-frames, as measured: 4.508 s, first frame at 208 ms.
        assert_eq!(compare(&ten_fps, &facts(4_508_000, 1), Some(range)), Ok(()));
        let slack = Slack::for_source(&ten_fps);
        let listing = b"video,0.208,K__\naudio,0.0,K__\n";
        assert_eq!(hidden(listing, listing, slack), Ok(208_000));
        assert_eq!(
            compare(&facts(4_000_000, 1), &facts(4_508_000, 1), Some(range)),
            Err(Mismatch::Length),
            "without a frame rate the floor holds"
        );
    }
}
