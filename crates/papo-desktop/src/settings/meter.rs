//! Voice and video's Level row (`docs/design.md` §17.9): the meter of what the microphone sends,
//! the sensitivity's mark on it while one is set by hand ("its mark is the sensitivity when not
//! automatic"), and Test microphone, which opens the microphone only while the test runs (never by itself
//! when the page opens, Christian 2026-11-29); Stop the test ends it, as leaving the page does.
//!
//! Owns the row's look and what its button asks for; running the test is the shell's
//! (`shell/settings_voice.rs`).

use rune::{El, col, el, row, text};

use super::chip::{Tone, chip};
use super::rows::{Meter, Row};
use crate::design::settings::{ROW_INSET_PT, ROW_MIN_HEIGHT, ROW_PADDING};
use crate::design::{Look, SPACE_LG, SPACE_MD, TYPE_BODY_MEDIUM, TYPE_CAPTION};
use crate::shell::Shell;
use crate::strings;

/// The meter's track, in points.
const METER_PT: (f32, f32) = (180.0, 8.0);
/// The quietest level the meter shows, in dBov; silence reads empty.
const FLOOR_DBOV: f32 = -60.0;
/// The sensitivity's mark: its width, and how far it stands out of the track at each end.
const MARK_PT: (f32, f32) = (2.0, 3.0);

/// The row: its title and line, the meter, then Test microphone or Stop the test.
pub(super) fn view(setting: &Row, meter: Meter, mark_dbov: Option<i8>, look: &Look) -> El {
    let testing = matches!(meter, Meter::Testing { .. });
    let fill = match meter {
        Meter::Testing {
            level_dbov: Some(level),
        } => share(level),
        Meter::Testing { level_dbov: None } | Meter::Off => 0.0,
    };
    let words = col().grow(1.0).min_w(0.0).child(
        text(setting.title.clone())
            .font(look.font(TYPE_BODY_MEDIUM))
            .color(look.palette.text_primary),
    );
    let words = match &setting.sub {
        Some(sub) => words.child(
            text(sub.clone())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_muted),
        ),
        None => words,
    };
    let radius = METER_PT.1 / 2.0;
    let track = el()
        .size(METER_PT.0, METER_PT.1)
        .radius(radius)
        .fill(look.palette.surface_code)
        .border(1.0, look.palette.line_subtle)
        .clip_rounded(radius)
        .role("meter")
        .label(setting.title.clone())
        .range_value(f64::from(fill), 0.0, 1.0)
        .child(
            el().size(METER_PT.0 * fill, METER_PT.1)
                .radius(radius)
                .fill(look.palette.call_speaking),
        );
    // The track clips its fill, so the mark stands beside it, over it.
    let track = el()
        .size(METER_PT.0, METER_PT.1)
        .child(track)
        .children(mark_dbov.map(|mark| {
            let at = METER_PT.0 * share(mark) - MARK_PT.0 / 2.0;
            el().absolute(at.max(0.0), -MARK_PT.1)
                .size(MARK_PT.0, METER_PT.1 + 2.0 * MARK_PT.1)
                .radius(MARK_PT.0 / 2.0)
                .fill(look.palette.text_secondary)
        }));
    let (word, press): (&str, fn(&mut Shell, &mut rune::Tx)) = if testing {
        (strings::settings_stop_test(), |shell, _tx| {
            shell.stop_microphone_test();
        })
    } else {
        (strings::settings_test_mic(), |shell, _tx| {
            shell.start_microphone_test();
        })
    };
    row()
        .key(setting.id.key())
        .w_full()
        .min_h(look.space(ROW_MIN_HEIGHT))
        .py(look.space(ROW_PADDING))
        .px(ROW_INSET_PT)
        .gap(look.space(SPACE_LG))
        .center_y()
        .child(words)
        .child(
            row()
                .gap(look.space(SPACE_MD))
                .center_y()
                .child(track)
                .child(chip(
                    "settings-mic-test".to_owned(),
                    word,
                    word,
                    Tone::Plain,
                    press,
                    look,
                )),
        )
}

/// How much of the track `level_dbov` fills: none at the floor or under it, all of it at 0. The
/// recorder's level bars use the same scale.
pub(crate) fn share(level_dbov: i8) -> f32 {
    ((f32::from(level_dbov) - FLOOR_DBOV) / -FLOOR_DBOV).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn the_meter_fills_from_the_floor_to_full_scale() {
        assert!((share(-127)).abs() < f32::EPSILON);
        assert!((share(-60)).abs() < f32::EPSILON);
        assert!((share(-30) - 0.5).abs() < f32::EPSILON);
        assert!((share(0) - 1.0).abs() < f32::EPSILON);
    }
}
