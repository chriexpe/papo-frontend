//! The editor's trim (`docs/design.md` §14.10, the audio editor): the kept part of a recording
//! between two handles, the playhead, and the times typed into Start and End.
//!
//! Pure: every time lands on the file's grid (the SDK's `TrimGrid::snap`), so what the handles
//! and fields show is what is sent. Playing and the waveform are the shell's.

use papo_sdk::{TrimGrid, TrimRange};
use rune::TextEdit;

/// The least the handles keep apart, in microseconds.
pub(crate) const MIN_KEPT_US: u64 = 500_000;
/// An arrow's step on the stage, in microseconds; with ⇧, one frame (`Trim::fine_step_us`).
pub(crate) const STAGE_STEP_US: u64 = 1_000_000;
/// A handle's arrow step without ⇧, in microseconds (a frame when frames are longer).
pub(crate) const HANDLE_STEP_US: u64 = 100_000;

/// Which handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handle {
    Start,
    End,
}

/// One recording's trim.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Trim {
    grid: TrimGrid,
    /// The kept part, snapped.
    kept: TrimRange,
    /// Where playing starts and the time above the playhead, in microseconds.
    pub(crate) playhead_us: u64,
}

impl Trim {
    /// The whole recording kept, or `opened` (an earlier Save) snapped.
    pub(crate) fn new(grid: TrimGrid, opened: Option<TrimRange>) -> Self {
        let whole = TrimRange {
            start_us: 0,
            end_us: grid.duration_us(),
        };
        let mut trim = Self {
            grid,
            kept: whole,
            playhead_us: 0,
        };
        // A stored range is taken through the handles, so one from another client that keeps
        // too little, or ends before it starts, is widened like a drag would be.
        if let Some(range) = opened.filter(|range| range.start_us < range.end_us) {
            trim.set(Handle::End, range.end_us);
            trim.set(Handle::Start, range.start_us);
            trim.set(Handle::End, range.end_us);
        }
        trim.playhead_us = trim.kept.start_us;
        trim
    }

    pub(crate) fn duration_us(&self) -> u64 {
        self.grid.duration_us()
    }

    pub(crate) const fn kept(&self) -> TrimRange {
        self.kept
    }

    /// The kept length, in microseconds.
    pub(crate) const fn kept_us(&self) -> u64 {
        self.kept.end_us - self.kept.start_us
    }

    /// What Save keeps: none when the whole recording is kept.
    pub(crate) fn saved(&self) -> Option<TrimRange> {
        (self.kept.start_us > 0 || self.kept.end_us < self.duration_us()).then_some(self.kept)
    }

    /// ⇧ with an arrow: one frame, at least a millisecond.
    pub(crate) fn fine_step_us(&self) -> u64 {
        self.grid.frame_us().max(1_000)
    }

    /// A handle's plain arrow step: 0.1 s, or a frame when frames are longer.
    pub(crate) fn handle_step_us(&self) -> u64 {
        HANDLE_STEP_US.max(self.grid.frame_us())
    }

    /// Moves `handle` to `at_us` (snapped), keeping at least `MIN_KEPT_US` (or the whole
    /// recording, when it is shorter) between the handles.
    pub(crate) fn set(&mut self, handle: Handle, at_us: u64) {
        let duration = self.duration_us();
        let least = MIN_KEPT_US.min(duration);
        let range = match handle {
            Handle::Start => TrimRange {
                start_us: at_us.min(self.kept.end_us.saturating_sub(least)),
                end_us: self.kept.end_us,
            },
            Handle::End => TrimRange {
                start_us: self.kept.start_us,
                end_us: at_us.max(self.kept.start_us + least).min(duration),
            },
        };
        if let Some(snapped) = self.grid.snap(range) {
            self.kept = snapped;
        }
    }

    /// Moves `handle` by `step_us`, back when `back`.
    pub(crate) fn nudge(&mut self, handle: Handle, step_us: u64, back: bool) {
        let from = match handle {
            Handle::Start => self.kept.start_us,
            Handle::End => self.kept.end_us,
        };
        let to = if back {
            from.saturating_sub(step_us)
        } else {
            from.saturating_add(step_us)
        };
        self.set(handle, to);
    }

    /// Moves the playhead to `at_us`, within the recording.
    pub(crate) fn seek(&mut self, at_us: u64) {
        self.playhead_us = at_us.min(self.duration_us());
    }

    /// Where Play starts: the playhead, or the start handle when the playhead is outside the
    /// kept part.
    pub(crate) fn play_from_us(&self) -> u64 {
        if (self.kept.start_us..self.kept.end_us).contains(&self.playhead_us) {
            self.playhead_us
        } else {
            self.kept.start_us
        }
    }

    /// Where a player is at `grid_us`, in its own milliseconds: an Opus recording's player
    /// shows its first sample at the stream's origin (`TrimGrid::start_us`).
    pub(crate) fn player_ms(&self, grid_us: u64) -> u64 {
        (grid_us + self.grid.start_us()) / 1000
    }

    /// The grid time of a player's `position_ms`.
    pub(crate) fn grid_us_at(&self, position_ms: u64) -> u64 {
        (position_ms * 1000).saturating_sub(self.grid.start_us())
    }

    /// The whole recording kept again (0).
    pub(crate) fn reset(&mut self) {
        *self = Self::new(self.grid, None);
    }
}

/// The trim as the editor holds it: the handles, and the Start and End
/// fields' text while it is typed.
pub(crate) struct TrimEdit {
    pub(crate) trim: Trim,
    pub(crate) start: TextEdit,
    pub(crate) end: TextEdit,
    /// Playing: the shell's player runs inside the kept part.
    pub(crate) playing: bool,
    /// The handle a drag on the stage holds; none while it moves the playhead.
    pub(crate) held: Option<Handle>,
    /// The recording can be cut: handles, fields and Reset show. Without, it can only be
    /// listened to.
    pub(crate) adjustable: bool,
}

impl TrimEdit {
    pub(crate) fn new(trim: Trim) -> Self {
        let mut edit = Self {
            trim,
            start: TextEdit::new(""),
            end: TextEdit::new(""),
            playing: false,
            held: None,
            adjustable: true,
        };
        edit.show_kept();
        edit
    }

    /// A recording the SDK can't cut, `duration_ms` long as its player reads it: it plays, with
    /// a playhead, but has no handles.
    pub(crate) fn listening(duration_ms: u64) -> Option<Self> {
        let grid = TrimGrid::new(1_000, duration_ms, 1, 0)?;
        Some(Self {
            adjustable: false,
            ..Self::new(Trim::new(grid, None))
        })
    }

    /// The fields show the handles' times again.
    pub(crate) fn show_kept(&mut self) {
        self.show_kept_of(Handle::Start);
        self.show_kept_of(Handle::End);
    }

    /// `handle`'s field shows its time again; the other field keeps what is
    /// typed in it.
    fn show_kept_of(&mut self, handle: Handle) {
        let kept = self.trim.kept();
        match handle {
            Handle::Start => self.start = TextEdit::new(format_time(kept.start_us)),
            Handle::End => self.end = TextEdit::new(format_time(kept.end_us)),
        }
    }

    pub(crate) fn field_mut(&mut self, handle: Handle) -> &mut TextEdit {
        match handle {
            Handle::Start => &mut self.start,
            Handle::End => &mut self.end,
        }
    }

    /// The typed time of `handle`'s field goes to its handle; one that is
    /// not a time is put back. A field left as shown (tenths of a second)
    /// leaves its handle where it is, on its frame.
    pub(crate) fn commit(&mut self, handle: Handle) {
        let kept = self.trim.kept();
        let (typed, at_us) = match handle {
            Handle::Start => (&self.start.text, kept.start_us),
            Handle::End => (&self.end.text, kept.end_us),
        };
        if *typed != format_time(at_us)
            && let Some(typed_us) = parse_time(typed)
        {
            self.trim.set(handle, typed_us);
        }
        self.show_kept_of(handle);
    }

    /// A drag on the stage began at `share` of its width: on a handle (within
    /// `grab` of the width), it holds that handle; else it moves the playhead.
    pub(crate) fn press(&mut self, share: f32, grab: f32) {
        let duration = self.trim.duration_us();
        let kept = self.trim.kept();
        let (start, end) = (
            share_of(kept.start_us, duration),
            share_of(kept.end_us, duration),
        );
        self.held = if !self.adjustable {
            None
        } else if (share - start).abs() <= grab && (share - start).abs() <= (share - end).abs() {
            Some(Handle::Start)
        } else if (share - end).abs() <= grab {
            Some(Handle::End)
        } else {
            None
        };
        self.drag(share);
    }

    /// The drag is at `share` of the stage's width.
    pub(crate) fn drag(&mut self, share: f32) {
        let at_us = time_at(share, self.trim.duration_us());
        match self.held {
            Some(handle) => {
                self.trim.set(handle, at_us);
                self.show_kept();
            }
            None => self.trim.seek(at_us),
        }
    }

    pub(crate) fn release(&mut self) {
        self.held = None;
    }
}

/// Where `at_us` falls in `duration_us`, 0 to 1: a place on the stage.
pub(crate) fn share_of(at_us: u64, duration_us: u64) -> f32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "a place on screen; a microsecond's precision is not seen"
    )]
    let share = (at_us as f64 / duration_us.max(1) as f64) as f32;
    share.clamp(0.0, 1.0)
}

/// The time at `share` (0 to 1) of `duration_us`.
fn time_at(share: f32, duration_us: u64) -> u64 {
    let share = f64::from(share.clamp(0.0, 1.0));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a share of a length in microseconds, within it"
    )]
    let at = (share * duration_us as f64).round() as u64;
    at.min(duration_us)
}

/// A typed time: seconds ("1.2", "1,2", "75"), or minutes and seconds ("0:01.2", "1:15"),
/// in microseconds. `None` for anything else.
pub(crate) fn parse_time(typed: &str) -> Option<u64> {
    // A decimal comma ("1,2") is a point.
    let typed = typed.trim().replace(',', ".");
    let typed = typed.as_str();
    let (minutes, seconds) = match typed.split_once(':') {
        Some((minutes, seconds)) => (minutes.parse::<u64>().ok()?, seconds),
        None => (0, typed),
    };
    let (whole, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    let whole: u64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    if fraction.len() > 6 || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let fraction_us = format!("{fraction:0<6}").parse::<u64>().ok()?;
    minutes
        .checked_mul(60)?
        .checked_add(whole)?
        .checked_mul(1_000_000)?
        .checked_add(fraction_us)
}

/// A time as the fields and the playhead show it: "0:01.2", tenths of a second.
pub(crate) fn format_time(us: u64) -> String {
    let tenths = us / 100_000;
    let (minutes, tenths) = (tenths / 600, tenths % 600);
    format!("{minutes}:{:02}.{}", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests;
