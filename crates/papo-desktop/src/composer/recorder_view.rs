//! The recorder (Christian, 2026-12-03, `docs/design.md` §3 Composer): while a voice message
//! records, the text pill's field row becomes it, under the reply bar and the tray, which stay.
//! ✕ discards; a red dot and the length; the live level as bars, newest at the right, drawn as
//! the audio player draws its waveform (§14.5). 🎙 beside the pill becomes ■ (`squircles`).
//!
//! Pure: what it shows comes from the shell (`shell/recording.rs`); ✕ and Escape go back to it.

use std::sync::Arc;

use rune::{El, KeyEvent, el, icon, row, text};

use crate::design::{
    AUDIO_BAR_GAP_PT, AUDIO_BAR_MAX_PT, AUDIO_BAR_MIN_PT, AUDIO_BAR_PT, COMPOSER_HEIGHT,
    FOCUS_RING_PT, Look, PILL_ICON_PT, PILL_OUTLINE_PT, RECORDER_DOT_PT, SEND_BUTTON, SPACE_MD,
    TYPE_SMALL,
};
use crate::icons::X;
use crate::shell::Shell;
use crate::strings;
use crate::tooltip::Tooltipped;

/// The element key of the recorder's ✕.
pub(crate) const RECORD_CANCEL_KEY: &str = "composer-record-cancel";

/// The element key of the recorder's bars, whose width (from the last layout) says how many
/// fit.
pub(crate) const RECORDER_BARS_KEY: &str = "composer-recorder-bars";

/// What the composer shows of the shown conversation's recording.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RecorderShown {
    /// The microphone is opening.
    Opening,
    /// Recording: its length, and the latest levels in dBov, oldest first.
    Recording { elapsed_ms: u64, levels: Arc<[i8]> },
    /// Stopped; its last audio is being written.
    Finishing { elapsed_ms: u64 },
}

impl RecorderShown {
    fn elapsed_ms(&self) -> u64 {
        match self {
            RecorderShown::Opening => 0,
            RecorderShown::Recording { elapsed_ms, .. }
            | RecorderShown::Finishing { elapsed_ms } => *elapsed_ms,
        }
    }

    fn levels(&self) -> &[i8] {
        match self {
            RecorderShown::Recording { levels, .. } => levels,
            RecorderShown::Opening | RecorderShown::Finishing { .. } => &[],
        }
    }

    /// Whether ■ still stops it: not once it is finishing.
    pub(crate) fn stoppable(&self) -> bool {
        !matches!(self, RecorderShown::Finishing { .. })
    }
}

/// What the composer draws of voice recording.
#[derive(Clone, Copy, Debug)]
pub(crate) enum RecorderLook<'a> {
    /// No 🎙: a message is edited, or a call is under way (left out, never greyed).
    Hidden,
    /// 🎙, ready to record.
    Ready,
    /// This conversation's recording: ■ beside the pill and the recorder in it; `bars_pt`, the
    /// bars' width at the last layout, none before the first.
    Active {
        shown: &'a RecorderShown,
        bars_pt: Option<f32>,
    },
}

/// The recorder in the field's row: ✕, the red dot, the length and the level bars filling the
/// rest of the row.
pub(crate) fn recorder_row(shown: &RecorderShown, bars_pt: Option<f32>, look: &Look) -> El {
    let inset_pt = (look.space(COMPOSER_HEIGHT) - look.space(SEND_BUTTON)) / 2.0;
    let clock = strings::clock(shown.elapsed_ms());
    let label = if shown.stoppable() {
        strings::record_label(&clock)
    } else {
        strings::record_finishing().to_owned()
    };
    row()
        .key("composer-recorder")
        .w_full()
        .min_h(look.space(COMPOSER_HEIGHT) - PILL_OUTLINE_PT * 2.0)
        .pl(inset_pt)
        .pr(look.space(SPACE_MD) + inset_pt)
        .py(inset_pt)
        .gap(look.space(SPACE_MD))
        .items_center()
        .role("group")
        .label(label)
        .on_key(|shell: &mut Shell, key: &KeyEvent, tx| shell.recorder_key(key, tx))
        .child(cancel_button(look))
        .child(
            el().size(RECORDER_DOT_PT, RECORDER_DOT_PT)
                .radius(RECORDER_DOT_PT / 2.0)
                .fill(look.palette.danger)
                .a11y_hidden(),
        )
        .child(
            text(clock)
                .font(look.font(TYPE_SMALL).mono())
                .color(look.palette.text_primary)
                .a11y_hidden(),
        )
        .child(level_bars(shown.levels(), bars_pt, look))
        .opacity(if shown.stoppable() { 1.0 } else { 0.6 })
}

/// ✕: discards the recording.
fn cancel_button(look: &Look) -> El {
    row()
        .size(look.space(SEND_BUTTON), look.space(SEND_BUTTON))
        .center()
        .radius(look.space(SEND_BUTTON) / 2.0)
        .role("button")
        .label(strings::record_cancel())
        .tooltip::<Shell>(RECORD_CANCEL_KEY, strings::record_cancel(), &[])
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .hover(look.on_pill(look.palette.surface_pill_hover))
        .hover_group()
        .on_press_tx(Shell::record_cancelled)
        .child(
            icon(&X, PILL_ICON_PT)
                .color(look.palette.text_secondary)
                .group_color(look.palette.text_primary),
        )
}

/// The latest levels as bars across `width_pt`, newest at the right; flat where there is no
/// reading yet, so the row never moves as they fill in. Before the first layout it draws none
/// and takes the room, so the next frame knows how many fit.
fn level_bars(levels: &[i8], width_pt: Option<f32>, look: &Look) -> El {
    let count = width_pt.map_or(0, bars_in);
    let latest = &levels[levels.len().saturating_sub(count)..];
    let flat = count - latest.len();
    let heights = std::iter::repeat_n(AUDIO_BAR_MIN_PT, flat).chain(latest.iter().map(|level| {
        let share = crate::settings::level_share(*level);
        AUDIO_BAR_MIN_PT + (AUDIO_BAR_MAX_PT - AUDIO_BAR_MIN_PT) * share
    }));
    let bars = heights.map(|height| {
        el().w(AUDIO_BAR_PT)
            .h(height)
            .radius(AUDIO_BAR_PT / 2.0)
            .fill(look.palette.text_primary)
            .a11y_hidden()
    });
    row()
        .key(RECORDER_BARS_KEY)
        .grow(1.0)
        .min_w(0.0)
        .h(AUDIO_BAR_MAX_PT)
        .gap(AUDIO_BAR_GAP_PT)
        .items_center()
        .justify_end()
        .clip_rounded(0.0)
        .children(bars)
}

/// How many bars, with their gaps, fit in `width_pt`.
fn bars_in(width_pt: f32) -> usize {
    let step_pt = AUDIO_BAR_PT + AUDIO_BAR_GAP_PT;
    // Whole bars only, and never negative; the last bar has no gap after it.
    let fit = ((width_pt + AUDIO_BAR_GAP_PT) / step_pt).floor().max(0.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a floored, non-negative count of bars across a window's width"
    )]
    let count = fit as usize;
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_fill_the_width_they_are_given() {
        assert_eq!(bars_in(0.0), 0);
        assert_eq!(bars_in(2.0), 1);
        assert_eq!(bars_in(6.0), 2);
        // 1000 pt holds 250 bars with their gaps.
        assert_eq!(bars_in(1000.0), 250);
    }
}
