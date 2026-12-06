//! Checking an export's output before it is handed to the SDK, which then verifies its structure
//! and, when anonymized, its keep-list: that it holds what was asked (as long as the range, with
//! video and every audio stream the source had), that no edit list hides frames or samples
//! outside the range (the packets a player shows are every packet the file holds), and that its
//! first seconds decode, so a copy cut on a keyframe flag that was not a clean entry point is
//! caught rather than sent.

use papo_sdk::{MediaFacts, TrimRange};

/// How far an output's length may stray from the range asked, in microseconds: a copy keeps
/// whole frames and audio packets at both ends.
const LENGTH_SLACK_US: u64 = 400_000;
/// A copy's first video frame may come this late, in microseconds (its B-frame delay).
const FIRST_FRAME_SLACK_US: u64 = 200_000;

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
}

/// The output's facts against the source's and the range asked.
pub(super) fn compare(
    source: &MediaFacts,
    output: &MediaFacts,
    range: Option<TrimRange>,
) -> Result<(), Mismatch> {
    let wanted = range.map_or(source.duration_us, |range| range.end_us - range.start_us);
    if output.duration_us.abs_diff(wanted) > LENGTH_SLACK_US {
        return Err(Mismatch::Length);
    }
    if source.video.is_some() != output.video.is_some() || output.audio.len() != source.audio.len()
    {
        return Err(Mismatch::Streams);
    }
    Ok(())
}

/// Packet counts read with the edit lists applied and ignored, and the first video packet's time
/// with them applied; equal counts mean nothing is hidden. Returns how long the output's first
/// packet comes before its first video frame (a copy's audio lead), in microseconds.
pub(super) fn hidden(shown: &[u8], stored: &[u8]) -> Result<u64, Mismatch> {
    let (shown_count, first_video, first_any) = count(shown);
    let (stored_count, _, _) = count(stored);
    if shown_count != stored_count {
        return Err(Mismatch::Hidden);
    }
    if first_video.is_some_and(|first| first > FIRST_FRAME_SLACK_US) {
        return Err(Mismatch::LateStart);
    }
    Ok(match (first_video, first_any) {
        (Some(video), Some(any)) => video.saturating_sub(any),
        _ => 0,
    })
}

/// Packets in `ffprobe -show_entries packet=codec_type,pts_time -of csv=p=0` output, and the
/// first video packet's and the first packet's times in microseconds.
fn count(listing: &[u8]) -> (usize, Option<u64>, Option<u64>) {
    let mut packets = 0;
    let mut first_video: Option<u64> = None;
    let mut first_any: Option<u64> = None;
    for line in listing.split(|byte| *byte == b'\n') {
        let Ok(line) = std::str::from_utf8(line) else {
            continue;
        };
        let mut fields = line.trim().split(',');
        let (Some(kind), Some(time)) = (fields.next(), fields.next()) else {
            continue;
        };
        packets += 1;
        let Ok(seconds) = time.parse::<f64>() else {
            continue;
        };
        if !seconds.is_finite() {
            continue;
        }
        let micros = micros(seconds.max(0.0));
        first_any = Some(first_any.map_or(micros, |first| first.min(micros)));
        if kind == "video" {
            first_video = Some(first_video.map_or(micros, |first| first.min(micros)));
        }
    }
    (packets, first_video, first_any)
}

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
        let stored = b"video,0.000000\nvideo,0.033\naudio,0.0\naudio,0.021\n";
        assert_eq!(hidden(stored, stored), Ok(0));
        let leading = b"video,0.072786\naudio,0.0\n";
        assert_eq!(hidden(leading, leading), Ok(72_786), "a copy's audio lead");
        let shown = b"video,0.033\naudio,0.0\naudio,0.021\n";
        assert_eq!(hidden(shown, stored), Err(Mismatch::Hidden));
        let late = b"video,1.5\naudio,0.0\n";
        assert_eq!(hidden(late, late), Err(Mismatch::LateStart));
    }
}
