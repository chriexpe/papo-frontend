//! A recording's timeline in the editor (`docs/design.md` §14.10, the audio
//! editor; `Papo-D7d` preview): trimming is cropping in time. The waveform
//! (the player's bars) fills a dark stage; the kept part sits in the
//! cropper's white frame, what is cut away dimmed as outside a crop; the
//! frame's sides are the handles; the playhead, in accent, carries its time.
//! Under it: play, the time played of the kept part, Start, End and Reset.
//!
//! A video draws its thumbnails across the stage instead (D7d's video
//! editor), with ticks above for its keyframes, where a cut without
//! re-encoding can start, and a dashed outline around the part really sent
//! when a lossless cut starts before the handle.
//!
//! Drawn from the editor's `TrimEdit` and the waveform or thumbnails the
//! shell read; the gestures and keys are `shell::trim_editing`'s.

use papo_sdk::TrimRange;
use papo_sdk_ui::Waveform;
use rune::{
    Color, Drag, El, KeyEvent, NativeSurface, SurfaceFit, col, el, icon, row, text, text_input,
};

use super::state::DIALOG_WIDTH_PT;
use super::trim::{Handle, TrimEdit, format_time, share_of};
use crate::design::{
    EDITOR_FRAME_EDGE_PT, EDITOR_OUTSIDE_ALPHA, EDITOR_STAGE, FOCUS_RING_PT, Look, PILL_OUTLINE_PT,
    RADIUS_CONTROL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TIMELINE_BAR_ALPHA, TIMELINE_BAR_PT,
    TIMELINE_FIELD_PT, TIMELINE_GRIP_PT, TIMELINE_HANDLE_PT, TIMELINE_HEIGHT_PT, TIMELINE_INSET_PT,
    TIMELINE_LABEL_ALPHA, TIMELINE_MAX_TICKS, TIMELINE_PLAY_PT, TIMELINE_PLAYHEAD_PT,
    TIMELINE_SENT_EDGE_PT, TIMELINE_STAGE_HEIGHT_PT, TIMELINE_TICK_GAP_PT, TIMELINE_TICK_PT,
    TYPE_CAPTION, TYPE_SMALL,
};
use crate::icons::{PAUSE, PLAY};
use crate::shell::Shell;
use crate::shell::call_keys::HearsCallKeys;
use crate::strings;

/// The timeline's element key: the stage's keys and drags.
pub(crate) const TRIM_KEY: &str = "editor-trim";

/// The timeline's width, in points.
const WIDTH_PT: f32 = DIALOG_WIDTH_PT - 2.0 * TIMELINE_INSET_PT.0;

/// What the timeline draws behind its frame.
pub(crate) enum Backdrop<'a> {
    /// A recording's waveform, once read.
    Waveform(Option<&'a Waveform>),
    /// A video's thumbnails (each once read), its keyframes, and the part a lossless cut
    /// really sends when it differs from the handles.
    Strip {
        thumbnails: &'a [Option<NativeSurface>],
        keyframes_us: &'a [u64],
        sent: Option<TrimRange>,
    },
}

/// The stage and the controls under it.
pub(crate) fn timeline(edit: &TrimEdit, backdrop: &Backdrop<'_>, look: &Look) -> El {
    col()
        .w_full()
        .child(stage(edit, backdrop, look))
        .child(controls(edit, look))
}

/// Where `at_us` is on the timeline, in points from its left.
fn x_of(edit: &TrimEdit, at_us: u64) -> f32 {
    share_of(at_us, edit.trim.duration_us()) * WIDTH_PT
}

fn stage(edit: &TrimEdit, backdrop: &Backdrop<'_>, look: &Look) -> El {
    let kept = edit.trim.kept();
    let (start, end) = (x_of(edit, kept.start_us), x_of(edit, kept.end_us));
    let outside = Color::BLACK.alpha(EDITOR_OUTSIDE_ALPHA);
    let edge = EDITOR_FRAME_EDGE_PT;
    let track = el()
        .key(TRIM_KEY)
        .pin(
            Some(TIMELINE_INSET_PT.0),
            Some(TIMELINE_INSET_PT.1),
            Some(TIMELINE_INSET_PT.0),
            None,
        )
        .h(TIMELINE_HEIGHT_PT)
        .role("group")
        .label(if edit.adjustable {
            strings::editor_trim_area()
        } else {
            strings::editor_listen_area()
        })
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_key(|shell: &mut Shell, key: &KeyEvent, _tx| shell.editor_trim_stage_key(key))
        .on_drag(|shell: &mut Shell, drag: &mut Drag, _tx| shell.editor_trim_drag(drag))
        .children(match backdrop {
            Backdrop::Waveform(waveform) => bars(*waveform),
            Backdrop::Strip {
                thumbnails,
                keyframes_us,
                ..
            } => strip(edit, thumbnails, keyframes_us),
        });
    // A recording that can't be cut plays with its playhead, and nothing to cut with.
    let track = if edit.adjustable {
        track
            .child(
                el().pin(Some(0.0), Some(0.0), None, Some(0.0))
                    .w(start)
                    .fill(outside),
            )
            .child(
                el().pin(Some(end), Some(0.0), Some(0.0), Some(0.0))
                    .fill(outside),
            )
            .child(
                el().pin(Some(start), Some(-edge), None, None)
                    .size(end - start, TIMELINE_HEIGHT_PT + 2.0 * edge)
                    .radius(look.radius(RADIUS_CONTROL))
                    .border(edge, Color::WHITE)
                    .a11y_hidden(),
            )
            .children(sent_outline(edit, backdrop))
            .child(playhead(edit, look))
            .child(handle(edit, Handle::Start, start, look))
            .child(handle(edit, Handle::End, end, look))
    } else {
        track.child(playhead(edit, look))
    };
    el().w_full()
        .h(TIMELINE_STAGE_HEIGHT_PT)
        .fill(EDITOR_STAGE)
        .child(track)
}

/// A video's thumbnails side by side across the timeline (dark until read), and a tick above
/// at each keyframe.
fn strip(edit: &TrimEdit, thumbnails: &[Option<NativeSurface>], keyframes_us: &[u64]) -> Vec<El> {
    let count = thumbnails.len().max(1);
    #[expect(clippy::cast_precision_loss, reason = "a dozen cells at most")]
    let cell = WIDTH_PT / count as f32;
    let mut parts: Vec<El> = thumbnails
        .iter()
        .enumerate()
        .filter_map(|(index, surface)| {
            let surface = surface.as_ref()?;
            #[expect(clippy::cast_precision_loss, reason = "a dozen cells at most")]
            let x = index as f32 * cell;
            Some(
                el().pin(Some(x), Some(0.0), None, None)
                    .size(cell, TIMELINE_HEIGHT_PT)
                    .native_surface(surface, SurfaceFit::Fill)
                    .a11y_hidden(),
            )
        })
        .collect();
    let (tick_width, tick_height) = TIMELINE_TICK_PT;
    // Hundreds of keyframes would be a smear: ticks only while they stay apart.
    let spaced = keyframes_us.len() <= TIMELINE_MAX_TICKS;
    if spaced {
        parts.extend(keyframes_us.iter().map(|at_us| {
            el().pin(
                Some(x_of(edit, *at_us) - tick_width / 2.0),
                Some(-tick_height - TIMELINE_TICK_GAP_PT),
                None,
                None,
            )
            .size(tick_width, tick_height)
            .fill(Color::WHITE.alpha(TIMELINE_BAR_ALPHA))
            .a11y_hidden()
        }));
    }
    parts
}

/// The dashed outline around the part a lossless cut really sends, when it starts before the
/// start handle.
fn sent_outline(edit: &TrimEdit, backdrop: &Backdrop<'_>) -> Option<El> {
    let Backdrop::Strip {
        sent: Some(sent), ..
    } = backdrop
    else {
        return None;
    };
    if *sent == edit.trim.kept() {
        return None;
    }
    let (start, end) = (x_of(edit, sent.start_us), x_of(edit, sent.end_us));
    let (edge, dash, gap) = TIMELINE_SENT_EDGE_PT;
    let outset = EDITOR_FRAME_EDGE_PT + edge;
    Some(
        el().pin(Some(start - outset), Some(-outset * 2.0), None, None)
            .size(
                end - start + 2.0 * outset,
                TIMELINE_HEIGHT_PT + 4.0 * outset,
            )
            .border(edge, Color::WHITE)
            .border_dash(dash, gap)
            .a11y_hidden(),
    )
}

/// The waveform's bars across the timeline, each as tall as its loudness;
/// flat ones while it is still read.
fn bars(waveform: Option<&Waveform>) -> Vec<El> {
    let (width, gap) = TIMELINE_BAR_PT;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a count of bars across a fixed width"
    )]
    let count = (WIDTH_PT / (width + gap)) as usize;
    let levels = waveform.map_or_else(|| vec![None; count], |waveform| waveform.bars(count));
    levels
        .into_iter()
        .enumerate()
        .map(|(index, level)| {
            let height = (level.unwrap_or(0.0) * TIMELINE_HEIGHT_PT).max(width);
            #[expect(clippy::cast_precision_loss, reason = "a bar's place, under 200")]
            let x = index as f32 * (width + gap);
            el().pin(
                Some(x),
                Some((TIMELINE_HEIGHT_PT - height) / 2.0),
                None,
                None,
            )
            .size(width, height)
            .radius(width / 2.0)
            .fill(Color::WHITE.alpha(TIMELINE_BAR_ALPHA))
            .a11y_hidden()
        })
        .collect()
}

/// The playhead and its time above it.
fn playhead(edit: &TrimEdit, look: &Look) -> El {
    let (width, reach) = TIMELINE_PLAYHEAD_PT;
    let x = x_of(edit, edit.trim.playhead_us);
    el().pin(Some(x - width / 2.0), Some(-reach), None, None)
        .size(width, TIMELINE_HEIGHT_PT + 2.0 * reach)
        .fill(look.palette.accent)
        .a11y_hidden()
        .child(
            el().pin(None, Some(-reach - look.space(SPACE_LG)), None, None)
                .center()
                .child(
                    text(format_time(edit.trim.playhead_us))
                        .font(look.font(TYPE_CAPTION).mono())
                        .color(Color::WHITE)
                        .px(look.space(SPACE_XS))
                        .radius(look.radius(RADIUS_CONTROL) / 2.0)
                        .fill(Color::BLACK.alpha(TIMELINE_LABEL_ALPHA)),
                ),
        )
}

/// One of the frame's sides: a white tab to drag, or to move with ← →.
fn handle(edit: &TrimEdit, which: Handle, x: f32, look: &Look) -> El {
    let (width, height, corner) = TIMELINE_HANDLE_PT;
    let (grip_width, grip_height) = TIMELINE_GRIP_PT;
    let kept = edit.trim.kept();
    let (key, name, at_us) = match which {
        Handle::Start => (
            "editor-trim-start",
            strings::editor_trim_start(),
            kept.start_us,
        ),
        Handle::End => ("editor-trim-end", strings::editor_trim_end(), kept.end_us),
    };
    el().key(key)
        .pin(
            Some(x - width / 2.0),
            Some((TIMELINE_HEIGHT_PT - height) / 2.0),
            None,
            None,
        )
        .size(width, height)
        .center()
        .radius(corner)
        .fill(Color::WHITE)
        .role("slider")
        .label(strings::editor_trim_handle(name, &format_time(at_us)))
        .range_value(seconds(at_us), 0.0, seconds(edit.trim.duration_us()))
        .range_step(seconds(edit.trim.handle_step_us()))
        .on_step(move |shell: &mut Shell, delta, _tx| {
            shell.editor_trim_handle_step(which, delta);
        })
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.accent)
        .on_key(move |shell: &mut Shell, key: &KeyEvent, _tx| {
            shell.editor_trim_handle_key(which, key)
        })
        .on_drag(move |shell: &mut Shell, drag: &mut Drag, _tx| {
            shell.editor_trim_handle_drag(which, drag, WIDTH_PT);
        })
        .child(
            el().size(grip_width, grip_height)
                .radius(grip_width / 2.0)
                .fill(EDITOR_STAGE.alpha(EDITOR_OUTSIDE_ALPHA)),
        )
}

/// A time in seconds, for assistive technology's value.
fn seconds(us: u64) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "a recording's length")]
    let seconds = us as f64 / 1_000_000.0;
    seconds
}

/// Play, the time played of the kept part, Start, End and Reset.
fn controls(edit: &TrimEdit, look: &Look) -> El {
    let (shape, label) = if edit.playing {
        (&PAUSE, strings::audio_pause())
    } else {
        (&PLAY, strings::audio_play())
    };
    let play = el()
        .key("editor-trim-play")
        .size(TIMELINE_PLAY_PT, TIMELINE_PLAY_PT)
        .center()
        .radius(TIMELINE_PLAY_PT / 2.0)
        .fill(look.palette.text_primary)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press(Shell::editor_trim_toggle_play)
        .child(icon(shape, 16.0).color(look.palette.surface_content));
    let kept = edit.trim.kept();
    let played = edit.trim.playhead_us.clamp(kept.start_us, kept.end_us) - kept.start_us;
    let clock = text(format!(
        "{} / {}",
        format_time(played),
        format_time(edit.trim.kept_us())
    ))
    .font(look.font(TYPE_SMALL).mono())
    .color(look.palette.text_secondary);
    let reset =
        crate::confirm::plain_button("editor-trim-reset", strings::editor_trim_reset(), look)
            .on_press(Shell::editor_trim_reset);
    let line = row()
        .w_full()
        .px(look.space(SPACE_LG))
        .py(look.space(SPACE_MD))
        .gap(look.space(SPACE_MD))
        .items_center()
        .child(play)
        .child(clock)
        .child(el().grow(1.0));
    if !edit.adjustable {
        return line;
    }
    line.child(field(edit, Handle::Start, look))
        .child(field(edit, Handle::End, look))
        .child(reset)
}

/// A Start or End field: a time typed and Enter moves its handle.
fn field(edit: &TrimEdit, which: Handle, look: &Look) -> El {
    let (label, key, text_edit, edit_of): (_, _, _, fn(&mut Shell) -> &mut rune::TextEdit) =
        match which {
            Handle::Start => (
                strings::editor_trim_start(),
                "editor-trim-start-field",
                &edit.start,
                Shell::editor_trim_start_mut,
            ),
            Handle::End => (
                strings::editor_trim_end(),
                "editor-trim-end-field",
                &edit.end,
                Shell::editor_trim_end_mut,
            ),
        };
    let input = text_input(text_edit, look.font(TYPE_SMALL).mono())
        .hearing_call_physical_releases()
        .key(key)
        .label(label)
        .grow(1.0)
        .color(look.palette.text_primary)
        .caret(look.palette.accent, look.palette.text_selection)
        .single_line()
        .on_edit(edit_of)
        .on_input_key(move |shell: &mut Shell, key: &KeyEvent, tx| {
            shell.editor_trim_field_key(which, key, tx)
        });
    let (width, height) = TIMELINE_FIELD_PT;
    row()
        .gap(look.space(SPACE_SM))
        .items_center()
        .child(
            text(label)
                .font(look.font(TYPE_SMALL))
                .color(look.palette.text_muted)
                .a11y_hidden(),
        )
        .child(
            row()
                .size(width, height)
                .px(look.space(SPACE_SM))
                .items_center()
                .radius(look.radius(RADIUS_CONTROL))
                .fill(look.palette.surface_content)
                .border(PILL_OUTLINE_PT, look.palette.line_strong)
                .child(input),
        )
}
