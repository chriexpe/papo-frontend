//! `FFmpeg`'s `-progress pipe:1` stream: blocks of `key=value` lines ending with
//! `progress=continue` or `progress=end`; only the output time and the end matter here.
//!
//! Ported from `DeepShrink` (<https://github.com/deeplabua/deepshrink>, revision
//! `92af7030401b62bb166de66d579341a397512ae3`, `crates/ffmpeg/src/progress.rs`), MIT licence,
//! copyright (c) 2026 Alexander Pervushen; the licence is `LICENSE-deepshrink-MIT.txt` beside
//! this file. Changed in the port: no floating-point fraction (the SDK's progress takes done and
//! total microseconds), and `N/A` output times are skipped.

/// One line that matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Progress {
    /// Output time written so far, in microseconds.
    OutTimeUs(u64),
    /// `progress=continue`.
    Continue,
    /// `progress=end`: the job finished writing.
    End,
}

/// Parses one line; `None` for keys that don't matter and values that don't parse.
pub(super) fn parse_line(line: &str) -> Option<Progress> {
    let (key, value) = line.split_once('=')?;
    match key.trim() {
        // `out_time_ms` is microseconds too: a long-standing naming quirk of FFmpeg's.
        "out_time_us" | "out_time_ms" => value.trim().parse().ok().map(Progress::OutTimeUs),
        "progress" => match value.trim() {
            "end" => Some(Progress::End),
            "continue" => Some(Progress::Continue),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! The donor's vectors.

    use super::*;

    #[test]
    fn output_times_are_microseconds_under_either_key() {
        assert_eq!(
            parse_line("out_time_us=1500000"),
            Some(Progress::OutTimeUs(1_500_000))
        );
        assert_eq!(
            parse_line("out_time_ms=2000000"),
            Some(Progress::OutTimeUs(2_000_000))
        );
        assert_eq!(parse_line("out_time_us=N/A"), None);
    }

    #[test]
    fn progress_markers_are_read() {
        assert_eq!(parse_line("progress=continue"), Some(Progress::Continue));
        assert_eq!(parse_line("progress=end"), Some(Progress::End));
    }

    #[test]
    fn other_keys_are_ignored() {
        assert_eq!(parse_line("frame=42"), None);
        assert_eq!(parse_line("bitrate=  456.7kbits/s"), None);
        assert_eq!(parse_line("no-equals-sign"), None);
    }
}
