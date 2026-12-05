//! Handles, steps and typed times on a voice message's grid.

use super::*;

/// 9.4 s of 48 kHz Opus in 20 ms frames, 312 samples of pre-skip.
fn voice() -> Trim {
    Trim::new(TrimGrid::new(48_000, 451_200, 960, 312).unwrap(), None)
}

#[test]
fn a_new_trim_keeps_everything_and_saves_nothing() {
    let trim = voice();
    assert_eq!(trim.kept_us(), trim.duration_us());
    assert_eq!(trim.saved(), None);
}

#[test]
fn handles_land_on_frames_and_never_cross() {
    let mut trim = voice();
    trim.set(Handle::Start, 1_234_000);
    trim.set(Handle::End, 7_800_000);
    let kept = trim.saved().unwrap();
    assert!(kept.start_us <= 1_234_000 && 1_234_000 - kept.start_us < 20_000);
    assert!(kept.end_us >= 7_800_000 && kept.end_us - 7_800_000 < 20_000);
    trim.set(Handle::Start, 9_000_000);
    assert!(trim.kept_us() >= MIN_KEPT_US);
    trim.set(Handle::End, 0);
    assert!(trim.kept_us() >= MIN_KEPT_US);
}

#[test]
fn arrows_step_by_a_frame_or_a_tenth() {
    let mut trim = voice();
    trim.set(Handle::Start, 2_000_000);
    let before = trim.kept().start_us;
    trim.nudge(Handle::Start, trim.fine_step_us(), false);
    assert_eq!(trim.kept().start_us - before, 20_000);
    trim.nudge(Handle::Start, trim.handle_step_us(), true);
    assert_eq!(before - trim.kept().start_us, 80_000);
    let end = trim.kept().end_us;
    trim.nudge(Handle::End, trim.fine_step_us(), true);
    assert!(end - trim.kept().end_us <= 20_000 && trim.kept().end_us < end);
}

#[test]
fn play_starts_inside_the_kept_part() {
    let mut trim = voice();
    trim.set(Handle::Start, 3_000_000);
    trim.seek(1_000_000);
    assert_eq!(trim.play_from_us(), trim.kept().start_us);
    trim.seek(4_000_000);
    assert_eq!(trim.play_from_us(), 4_000_000);
    trim.reset();
    assert_eq!(trim.saved(), None);
}

#[test]
fn typed_times_read_as_seconds_or_minutes() {
    assert_eq!(parse_time("1.2"), Some(1_200_000));
    assert_eq!(parse_time("0:01.2"), Some(1_200_000));
    assert_eq!(parse_time(" 1:15 "), Some(75_000_000));
    assert_eq!(parse_time(".5"), Some(500_000));
    for wrong in ["", "a", "1.2.3", "1:x", "-1", "1.1234567"] {
        assert_eq!(parse_time(wrong), None, "{wrong}");
    }
    assert_eq!(format_time(1_234_000), "0:01.2");
    assert_eq!(format_time(75_000_000), "1:15.0");
}

#[test]
fn a_stored_range_too_short_or_backwards_is_widened_not_a_crash() {
    let grid = TrimGrid::new(48_000, 451_200, 960, 312).unwrap();
    let near_end = Trim::new(
        grid,
        Some(TrimRange {
            start_us: 9_350_000,
            end_us: 9_400_000,
        }),
    );
    assert!(near_end.kept_us() >= MIN_KEPT_US);
    let mut trim = near_end;
    trim.set(Handle::End, 0);
    trim.nudge(Handle::End, 100_000, true);
    assert!(trim.kept_us() >= MIN_KEPT_US);
    let backwards = Trim::new(
        grid,
        Some(TrimRange {
            start_us: 5_000_000,
            end_us: 1_000_000,
        }),
    );
    assert_eq!(backwards.saved(), None);
}

#[test]
fn committing_one_field_keeps_what_is_typed_in_the_other() {
    let mut edit = TrimEdit::new(voice());
    edit.start.replace_text("2");
    edit.end.replace_text("5");
    edit.commit(Handle::Start);
    assert_eq!(edit.end.text, "5");
    edit.commit(Handle::End);
    let kept = edit.trim.kept();
    assert!(kept.start_us <= 2_000_000 && kept.end_us >= 5_000_000 && kept.end_us < 5_020_000);
}

#[test]
fn a_player_s_time_is_the_grid_s_moved_by_the_stream_s_start() {
    // A live recording whose player shows its first sample 0.2 s in.
    let grid = TrimGrid::new(48_000, 451_200, 960, 312)
        .unwrap()
        .starting_at(9_600);
    let trim = Trim::new(grid, None);
    assert_eq!(trim.player_ms(0), 200);
    assert_eq!(trim.player_ms(1_000_000), 1_200);
    assert_eq!(trim.grid_us_at(1_200), 1_000_000);
    assert_eq!(
        trim.grid_us_at(100),
        0,
        "before the first sample is the start"
    );
}
