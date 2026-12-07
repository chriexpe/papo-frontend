//! Settings' page previews, headless (`docs/design.md` §8): Appearance leads with the showroom's
//! landing scene, its sub-pages keep it above their rows, Conversations and Message highlights
//! show their own samples; a search hides every preview and lets their media go, and so does
//! closing the panel. Sample rows are inert and drawn by the conversation's renderer. A short
//! window keeps the controls first: the preview scrolls with them, or shows not at all.

use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::settings::{open, rect, saved};
use super::*;
use crate::appearance::ShapeValue;
use crate::settings::view::PAGE_ROOM_KEY;
use crate::settings::{PageId, RowId};
use crate::showroom::picks;
use crate::timeline::rows::message_key;

fn settings_on(page: PageId) -> Runtime<Shell> {
    let mut rt = app();
    rt.update(|shell, _tx| shell.refresh_showroom());
    open(&mut rt);
    rt.update(|shell, tx| shell.settings_page(page, tx));
    for _ in 0..3 {
        rt.frame(FRAME_S);
    }
    rt
}

fn shows_rows(rt: &Runtime<Shell>, ids: &[Uuid]) -> bool {
    ids.iter().all(|id| rt.find(&message_key(*id)).is_some())
}

#[test]
fn appearance_leads_with_the_landing_scene_as_the_conversation_draws_it() {
    let rt = settings_on(PageId::Appearance);
    assert!(rt.find(crate::sample_frame::SAMPLE_FRAME_KEY).is_some());
    assert!(shows_rows(&rt, &picks::LANDING));
    assert!(
        rt.find("settings-pinned-preview").is_none(),
        "it scrolls with the page"
    );
    let tree = tree(&rt);
    assert!(tree.contains("Example conversation"), "{tree}");
}

#[test]
fn a_sub_page_keeps_its_preview_above_the_rows() {
    for page in [PageId::Background, PageId::Shape, PageId::Highlights] {
        let rt = settings_on(page);
        assert!(rt.find("settings-pinned-preview").is_some(), "{page:?}");
    }
}

#[test]
fn conversations_and_highlights_show_their_own_samples() {
    let rt = settings_on(PageId::Conversations);
    assert!(shows_rows(&rt, &picks::CONVERSATION_TEXT));
    assert!(shows_rows(&rt, &picks::CONVERSATION_MEDIA));
    assert!(shows_rows(&rt, &picks::CONVERSATION_CARD));
    let rt = settings_on(PageId::Highlights);
    assert!(shows_rows(&rt, &picks::HIGHLIGHTS));
}

#[test]
fn sample_rows_take_no_press_or_focus() {
    let rt = settings_on(PageId::Appearance);
    let frame = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(&*message_key(picks::OWN)))
        .expect("the row");
    assert!(!frame.focusable, "an example row is inert");
}

#[test]
fn a_search_hides_the_preview_and_lets_its_media_go() {
    let mut rt = settings_on(PageId::Conversations);
    rt.update(|shell, _tx| {
        shell.poll_samples();
    });
    assert!(!rt.state.shown_sample_messages().is_empty());
    type_text(&mut rt, "spacing");
    rt.update(|shell, _tx| {
        shell.poll_samples();
    });
    assert!(rt.find(crate::sample_frame::SAMPLE_FRAME_KEY).is_none());
    assert!(rt.state.shown_sample_messages().is_empty());
    assert!(rt.state.sample_span.is_none());
}

#[test]
fn closing_the_panel_lets_the_samples_go() {
    let mut rt = settings_on(PageId::Appearance);
    rt.update(|shell, _tx| {
        shell.poll_samples();
        shell.sample_viewport_moved(100.0, 300.0);
    });
    rt.update(|shell, _tx| shell.close_settings());
    rt.update(|shell, _tx| {
        shell.poll_samples();
    });
    assert!(rt.state.shown_samples().is_empty());
    assert!(rt.state.sample_span.is_none());
}

#[test]
fn pages_without_a_preview_stay_on_their_controls() {
    for page in [PageId::General, PageId::Diagnostics, PageId::Privacy] {
        let rt = settings_on(page);
        assert!(
            rt.find(crate::sample_frame::SAMPLE_FRAME_KEY).is_none(),
            "{page:?}"
        );
    }
}

#[test]
fn a_preview_scrolled_out_of_its_page_shows_none_of_its_samples() {
    let mut rt = settings_on(PageId::Conversations);
    rt.update(|shell, _tx| {
        shell.poll_samples();
        shell.sample_viewport_moved(100.0, 380.0);
        shell.sample_clip_moved(500.0, 300.0);
    });
    let span = rt.state.shown_sample_span().expect("a span");
    assert!(
        span.1 - span.0 <= 0.0,
        "nothing of it in the body: {span:?}"
    );
    rt.update(|shell, _tx| {
        shell.sample_clip_moved(300.0, 300.0);
    });
    assert_eq!(rt.state.shown_sample_span(), Some((300.0, 480.0)));
}

/// Settings on Shape and type in a window `size_pt` big, settled.
fn shape_page_at(size_pt: (f32, f32)) -> Runtime<Shell> {
    let accounts = Accounts {
        saved: 1,
        signed_out: Vec::new(),
    };
    let mut rt = runtime_sized(accounts, size_pt);
    open(&mut rt);
    rt.update(|shell, tx| shell.settings_page(PageId::Shape, tx));
    settles(&mut rt);
    rt
}

/// Whether element `inner` lies wholly inside element `outer`.
fn inside(rt: &Runtime<Shell>, inner: &str, outer: &str) -> bool {
    let [x, y, w, h] = rect(rt, inner);
    let [ox, oy, ow, oh] = rect(rt, outer);
    x >= ox - 0.5 && y >= oy - 0.5 && x + w <= ox + ow + 0.5 && y + h <= oy + oh + 0.5
}

#[test]
fn minimum_window_scrolls_focused_navigation_and_keeps_search_in_place() {
    check_minimum_navigation(shape_page_at((360.0, 400.0)));
}

#[cfg(target_os = "linux")]
#[test]
fn maximum_text_and_spacing_keep_localized_navigation_reachable() {
    const EXPECTED: &str = "PAPO_TEST_MINIMUM_SETTINGS_TITLE";
    let Ok(title) = std::env::var(EXPECTED) else {
        // The compiled catalog is process-wide. Each child runs only this test, so switching
        // the real catalog cannot change the text of another parallel test.
        let thread = std::thread::current();
        let test = thread.name().expect("named test");
        for (locale, label) in [("en-US", "Diagnostics"), ("pt-BR", "Diagnóstico")] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test])
                .env("LANGUAGE", locale)
                .env(EXPECTED, label)
                .status()
                .unwrap();
            assert!(status.success(), "minimum window with {locale}");
        }
        return;
    };
    crate::strings::use_system_language();
    let mut rt = shape_page_at((360.0, 400.0));
    let mut appearance = saved(&rt);
    appearance.shape.text_pt = ShapeValue::TextSize.range().1;
    appearance.shape.spacing = ShapeValue::Spacing.range().1;
    rt.update(|shell, tx| shell.set_appearance(appearance, tx));
    settles(&mut rt);
    assert_eq!(crate::strings::settings_diagnostics(), title);
    check_minimum_navigation(rt);
}

fn check_minimum_navigation(mut rt: Runtime<Shell>) {
    let search = rect(&rt, crate::settings::SEARCH_KEY);
    let last = "settings-nav-Diagnostics";
    rt.accessibility_action(last, Action::Focus, None);
    settles(&mut rt);
    assert!(inside(&rt, last, "settings-nav-scroll"));
    assert_eq!(rect(&rt, crate::settings::SEARCH_KEY), search);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(FRAME_S);
    assert_eq!(rt.state.settings().unwrap().page(), PageId::Diagnostics);
    assert!(tree(&rt).contains(crate::strings::settings_diagnostics()));
}

#[test]
fn a_short_window_keeps_a_sub_pages_controls_first_and_usable() {
    // The supported minimum height, wide enough that the width never decides.
    let mut rt = shape_page_at((1000.0, 400.0));
    assert!(
        rt.find("settings-pinned-preview").is_none(),
        "no preview over the rows"
    );
    assert!(
        rt.find(crate::sample_frame::SAMPLE_FRAME_KEY).is_none(),
        "too short for one at all"
    );
    assert!(
        rt.state.shown_samples().is_empty(),
        "so none of its media are held"
    );
    let [_, _, _, body_pt] = rect(&rt, "settings-body");
    assert!(body_pt >= 150.0, "the rows keep their room: {body_pt}");
    // The keyboard reaches a slider below the fold, scrolls it into view, and it works.
    let text_size = RowId::Slider(ShapeValue::TextSize).key();
    rt.accessibility_action(&text_size, Action::Focus, None);
    settles(&mut rt);
    assert!(
        inside(&rt, &text_size, "settings-body"),
        "scrolled into view"
    );
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    rt.frame(FRAME_S);
    assert_eq!(saved(&rt).shape.text_pt, 15.0, "the arrow key changed it");
    // And the pointer: the wheel brings another slider into view, and a drag along it works.
    let roundness = RowId::Slider(ShapeValue::Roundness).key();
    let [bx, by, bw, bh] = rect(&rt, "settings-body");
    for _ in 0..20 {
        if inside(&rt, &roundness, "settings-body") {
            break;
        }
        let up = rect(&rt, &roundness)[1] < by;
        rt.wheel(bx + bw / 2.0, by + bh / 2.0, if up { 60.0 } else { -60.0 });
        settles(&mut rt);
    }
    assert!(
        inside(&rt, &roundness, "settings-body"),
        "the wheel reaches it"
    );
    let before = saved(&rt).shape.roundness;
    let [x, y, w, h] = rect(&rt, &roundness);
    rt.pointer_down(x + 14.0, y + h / 2.0);
    rt.frame(FRAME_S);
    rt.pointer_move(x + w - 14.0, y + h / 2.0);
    rt.frame(FRAME_S);
    rt.pointer_up(x + w - 14.0, y + h / 2.0);
    rt.frame(FRAME_S);
    assert!(saved(&rt).shape.roundness > before, "the drag changed it");
}

#[test]
fn a_sub_pages_preview_follows_the_window_height_both_ways() {
    let mut rt = shape_page_at((1000.0, 900.0));
    assert!(
        rt.find("settings-pinned-preview").is_some(),
        "room for both"
    );
    assert!(shows_rows(&rt, &picks::LANDING));
    let [_, _, _, body_pt] = rect(&rt, "settings-body");
    assert!(body_pt >= 200.0, "the rows keep theirs under it: {body_pt}");
    // Shorter: it scrolls with the rows, then goes, and its media with it.
    rt.set_viewport((1000.0, 560.0), 1.0);
    settles(&mut rt);
    assert!(rt.find("settings-pinned-preview").is_none());
    assert!(
        rt.find(crate::sample_frame::SAMPLE_FRAME_KEY).is_some(),
        "leading the rows"
    );
    assert!(!rt.state.shown_samples().is_empty());
    rt.set_viewport((1000.0, 400.0), 1.0);
    settles(&mut rt);
    assert!(rt.find(crate::sample_frame::SAMPLE_FRAME_KEY).is_none());
    rt.update(|shell, _tx| {
        shell.poll_samples();
    });
    assert!(rt.state.shown_samples().is_empty());
    assert!(rt.state.sample_span.is_none(), "nothing of it plays");
    // Taller again: back above the rows.
    rt.set_viewport((1000.0, 900.0), 1.0);
    settles(&mut rt);
    assert!(rt.find("settings-pinned-preview").is_some());
    assert!(rt.find(PAGE_ROOM_KEY).is_some());
}
