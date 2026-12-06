//! Settings' page previews, headless (`docs/design.md` §8): Appearance leads with the showroom's
//! landing scene, its sub-pages keep it above their rows, Conversations and Message highlights
//! show their own samples; a search hides every preview and lets their media go, and so does
//! closing the panel. Sample rows are inert and drawn by the conversation's renderer.

use rune::Runtime;

use super::settings::open;
use super::*;
use crate::settings::PageId;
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
