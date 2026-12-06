//! A video's body in the editor (`docs/design.md` §14.10, the video editor; `Papo-D7d-mock.html`):
//! its preview over the timeline of thumbnails, the line saying how the cut lands, "Cut exactly
//! here" when the start is off a keyframe, Size (a dropdown: Original or Fit to size, and Fit's
//! ceiling), and under it what the plan expects or why it can't, with the switch that agrees to
//! a lower resolution when the size needs one. Size is left out where this device can't
//! re-encode.
//!
//! Pure: drawn from the editor's choices and the SDK's plan of them.

use papo_sdk::{ExportPlan, ExportRefusal, FrameRateChoice, SizeChoice, TrimCut};
use rune::{Color, El, NativeSurface, SurfaceFit, col, el, icon, row, text};

use super::super::state::Editor;
use super::super::timeline::{Backdrop, timeline};
use super::super::trim::{TrimEdit, format_time};
use super::super::video::VideoChoices;
use super::OptionRow;
use crate::design::{
    EDITOR_STAGE, FIELD_HEIGHT_PT, FOCUS_RING_PT, Look, PILL_OUTLINE_PT, RADIUS_CONTROL, SPACE_LG,
    SPACE_MD, SPACE_SM, SPACE_XXL, TYPE_BODY, TYPE_CAPTION, TYPE_SMALL, VIDEO_PREVIEW_HEIGHT_PT,
};
use crate::icons::{CHEVRON_DOWN, COMPRESS, CUT, VIDEO};
use crate::shell::Shell;
use crate::shell::video_editing::{FIT_KEY, SIZE_KEY};
use crate::strings;

/// The preview, the timeline and the video's own rows.
pub(super) fn body(
    editor: &Editor,
    edit: &TrimEdit,
    video: &VideoChoices,
    preview: Option<&NativeSurface>,
    thumbnails: &[Option<NativeSurface>],
    look: &Look,
) -> El {
    let plan = plan_of(editor, edit, video);
    let sent = plan.as_ref().ok().and_then(|plan| plan.expected.range);
    let mut stage = el()
        .w_full()
        .h(VIDEO_PREVIEW_HEIGHT_PT)
        .fill(EDITOR_STAGE)
        .a11y_hidden();
    if let Some(surface) = preview {
        stage = stage.native_surface(surface, SurfaceFit::Fit);
    }
    let backdrop = Backdrop::Strip {
        thumbnails,
        keyframes_us: &video.facts.keyframes_us,
        sent,
    };
    col()
        .w_full()
        .child(stage)
        .child(timeline(edit, &backdrop, look))
        .child(rows(editor, edit, video, &plan, look))
}

/// The SDK's plan of what Save would send now.
pub(super) fn plan_of(
    editor: &Editor,
    edit: &TrimEdit,
    video: &VideoChoices,
) -> Result<ExportPlan, ExportRefusal> {
    let anonymize = editor.saved().edit.anonymize;
    video.plan(edit.trim.saved(), anonymize)
}

fn rows(
    editor: &Editor,
    edit: &TrimEdit,
    video: &VideoChoices,
    plan: &Result<ExportPlan, ExportRefusal>,
    look: &Look,
) -> El {
    let mut rows = col()
        .w_full()
        .px(look.space(SPACE_XXL))
        .pt(look.space(SPACE_MD))
        .gap(look.space(SPACE_MD));
    let trimmed = edit.trim.saved().is_some();
    let fitting = matches!(video.size, SizeChoice::FitTo { .. });
    if trimmed {
        // An automatic size's cut is the one it falls back to; a fit's is always exact.
        let cut_plan = if matches!(video.size, SizeChoice::Automatic { .. }) {
            &video.cut_plan(edit.trim.saved(), editor.saved().edit.anonymize)
        } else {
            plan
        };
        rows = rows.child(cut_line(edit, video, cut_plan, fitting, look));
        let anonymize = editor.saved().edit.anonymize;
        if !fitting && video.offers_exact(edit.trim.saved(), anonymize) {
            rows = rows.child(
                OptionRow {
                    key: "editor-exact-cut",
                    shape: &CUT,
                    title: strings::editor_cut_exact_switch(),
                    sub: strings::editor_cut_exact_sub(),
                    on: video.cut == TrimCut::Exact,
                    disabled: false,
                    pressed: Shell::editor_toggle_exact_cut,
                }
                .view(look),
            );
        }
    }
    if video.offers_size() {
        rows = rows.child(size_row(video, look));
        // Fit's frame rate, where the source runs above 30.
        if fitting && video.lower_frame_rate().is_some() {
            rows = rows.child(
                OptionRow {
                    key: "editor-lower-frame-rate",
                    shape: &VIDEO,
                    title: strings::editor_fit_frame_rate(),
                    sub: strings::editor_fit_frame_rate_sub(),
                    on: video.frame_rate == FrameRateChoice::AtMost30,
                    disabled: false,
                    pressed: Shell::editor_toggle_frame_rate,
                }
                .view(look),
            );
        }
    }
    rows = rows.children(outcome(
        video,
        edit.trim.saved(),
        plan,
        trimmed || fitting,
        look,
    ));
    rows
}

/// "Lossless cut · 0:01.63 – 0:05.50" (and why it starts early), or how an exact cut is made.
fn cut_line(
    edit: &TrimEdit,
    video: &VideoChoices,
    plan: &Result<ExportPlan, ExportRefusal>,
    fitting: bool,
    look: &Look,
) -> El {
    let reencodes = plan.as_ref().is_ok_and(|plan| plan.expected.reencodes);
    let kept = edit.trim.kept();
    // A size re-encodes whatever cut it carries, so the cut is exact.
    let words = if fitting {
        strings::editor_cut_exact_with_size().to_owned()
    } else if reencodes || video.cut == TrimCut::Exact {
        strings::editor_cut_exact().to_owned()
    } else {
        let sent = plan
            .as_ref()
            .ok()
            .and_then(|plan| plan.expected.range)
            .unwrap_or(kept);
        let line =
            strings::editor_cut_lossless(&format_time(sent.start_us), &format_time(sent.end_us));
        if sent.start_us < kept.start_us {
            format!("{line} · {}", strings::editor_cut_lossless_why())
        } else {
            line
        }
    };
    text(words)
        .key("editor-cut-line")
        .font(look.font(TYPE_SMALL).mono())
        .color(look.palette.text_muted)
        .wrap()
}

/// Size, its dropdown, and Fit's ceiling dropdown.
fn size_row(video: &VideoChoices, look: &Look) -> El {
    let (value, fit) = match video.size {
        SizeChoice::FitTo { max_bytes } => (strings::editor_size_fit(), Some(max_bytes)),
        SizeChoice::Automatic { .. } => (strings::editor_size_automatic(), None),
        SizeChoice::Smaller { .. } => (strings::editor_size_smaller(), None),
        _ => (strings::editor_size_original(), None),
    };
    let mut line = row()
        .w_full()
        .gap(look.space(SPACE_LG))
        .items_center()
        .child(
            icon(&COMPRESS, 16.0)
                .color(look.palette.text_secondary)
                .a11y_hidden(),
        )
        .child(
            text(strings::editor_size())
                .font(look.font(TYPE_BODY))
                .color(look.palette.text_primary)
                .grow(1.0),
        )
        .child(dropdown(
            SIZE_KEY,
            strings::editor_size(),
            value,
            Shell::editor_size_menu,
            look,
        ));
    if let Some(bytes) = fit {
        let ceiling = strings::editor_fit_up_to(bytes.min(video.room_bytes));
        line = line.child(dropdown(
            FIT_KEY,
            strings::editor_size_fit(),
            &ceiling,
            Shell::editor_fit_menu,
            look,
        ));
    }
    line
}

/// A dropdown's button: its value and a chevron; opens its menu below it.
fn dropdown(key: &'static str, name: &str, value: &str, open: fn(&mut Shell), look: &Look) -> El {
    row()
        .key(key)
        .h(FIELD_HEIGHT_PT)
        .px(look.space(SPACE_MD))
        .gap(look.space(SPACE_SM))
        .items_center()
        .radius(look.radius(RADIUS_CONTROL))
        .fill(look.palette.surface_content)
        .border(PILL_OUTLINE_PT, look.palette.line_pill)
        .hover(look.palette.surface_hover)
        .role("button")
        .label(format!("{name}, {value}"))
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press(open)
        .child(
            text(value.to_owned())
                .font(look.font(TYPE_BODY))
                .color(look.palette.text_primary),
        )
        .child(
            icon(&CHEVRON_DOWN, 14.0)
                .color(look.palette.text_muted)
                .a11y_hidden(),
        )
}

/// What the plan expects ("About 24 MB, from 61 MB"), or why it can't, with the switch that
/// agrees to a lower resolution.
fn outcome(
    video: &VideoChoices,
    trim: Option<papo_sdk::TrimRange>,
    plan: &Result<ExportPlan, ExportRefusal>,
    changed: bool,
    look: &Look,
) -> Vec<El> {
    let caption = |words: String, colour: Color| {
        text(words)
            .key("editor-estimate")
            .font(look.font(TYPE_CAPTION))
            .color(colour)
            .wrap()
    };
    let original = video.facts.size_bytes;
    let mut out = Vec::new();
    match plan {
        // Over what the message has left, with nothing that would bring it under: Save waits
        // (`Editor::video_plannable`).
        Ok(plan) if plan.compaction.is_none() && plan.expected.bytes > video.room_bytes => out
            .push(caption(
                strings::editor_estimate_over(plan.expected.bytes, video.room_bytes),
                look.palette.danger,
            )),
        // Automatic: at most what goes without it, or why it won't compact.
        // An automatic size: what it will try and its bound (the size is known once it ran),
        // or why it won't compact.
        Ok(plan)
            if matches!(
                video.size,
                SizeChoice::Automatic { .. } | SizeChoice::Smaller { .. }
            ) =>
        {
            let lean = matches!(
                video.size,
                SizeChoice::Automatic {
                    only_if_large: true,
                    ..
                }
            ) && !papo_sdk::video_plan::is_large(&video.facts, trim);
            let over = papo_sdk::video_plan::part_bytes(&video.facts, trim) > video.room_bytes;
            let words = match (plan.compaction, video.size) {
                (Some(_), SizeChoice::Smaller { .. }) => strings::editor_estimate_smaller(
                    video.lower_frame_rate().map(frame_rate_words),
                    video.room_bytes,
                ),
                (Some(_), _) if over => strings::editor_estimate_automatic_fit(video.room_bytes),
                (Some(_), _) => strings::editor_estimate_automatic(plan.expected.bytes),
                (None, _) if lean => strings::editor_automatic_efficient().to_owned(),
                (None, _) => strings::editor_automatic_kept().to_owned(),
            };
            out.push(caption(words, look.palette.text_muted));
        }
        Ok(plan) if changed => {
            out.push(caption(
                strings::editor_estimate(plan.expected.bytes, original),
                look.palette.text_muted,
            ));
            if let (Some(side), Some(_)) = (plan.expected.short_side, video.allow_height) {
                out.push(lower_switch(side, true, look));
            }
        }
        Ok(_) => out.push(caption(
            strings::editor_estimate_original(original),
            look.palette.text_muted,
        )),
        Err(ExportRefusal::NeedsLowerResolution { short_side }) => {
            let max = match video.size_sent() {
                SizeChoice::FitTo { max_bytes } => max_bytes,
                _ => video.room_bytes,
            };
            let from = video.facts.video.map_or(0, |facts| facts.short_side());
            out.push(caption(
                strings::editor_fit_tradeoff(max, from),
                look.palette.text_secondary,
            ));
            out.push(lower_switch(*short_side, false, look));
        }
        Err(ExportRefusal::NothingToDo) => {
            out.push(caption(
                strings::editor_estimate_original(original),
                look.palette.text_muted,
            ));
        }
        Err(refusal) => out.push(caption(
            refusal_words(*refusal).to_owned(),
            look.palette.danger,
        )),
    }
    out
}

/// "Send at 720p".
fn lower_switch(short_side: u32, on: bool, look: &Look) -> El {
    let title = strings::editor_fit_lower(short_side);
    // The switch row's title is static; this one carries the side, so it is drawn here.
    row()
        .key("editor-lower")
        .w_full()
        .gap(look.space(SPACE_LG))
        .items_center()
        .role("switch")
        .label(title.clone())
        .checked(on)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press(move |shell: &mut Shell| shell.editor_set_lower(short_side, !on))
        .child(
            text(title)
                .font(look.font(TYPE_BODY))
                .color(look.palette.text_primary)
                .grow(1.0)
                .a11y_hidden(),
        )
        .child(crate::settings::switch(on, look))
}

fn refusal_words(refusal: ExportRefusal) -> &'static str {
    match refusal {
        ExportRefusal::HighBitDepth => strings::editor_cant_reencode_depth(),
        ExportRefusal::Chroma => strings::editor_cant_reencode_chroma(),
        ExportRefusal::ExtraStreams => strings::editor_cant_reencode_tracks(),
        ExportRefusal::CannotCopy => strings::editor_cant_copy(),
        _ => strings::editor_fit_impossible(),
    }
}

/// A frame rate as people read it: "30", "29.97", "25".
fn frame_rate_words(rate: papo_sdk::FrameRate) -> String {
    let millihertz = rate.millihertz();
    if millihertz.is_multiple_of(1000) {
        (millihertz / 1000).to_string()
    } else {
        format!("{}.{:02}", millihertz / 1000, millihertz % 1000 / 10)
    }
}
