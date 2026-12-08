//! The reading controls over the rows: boundaries that move no row, ⌛
//! and ↓ as the reader's place and the SDK's overlay say, ↓'s arrivals
//! badge, ⌛'s pill with Cancel, and the presses each sends.

use std::sync::Arc;

use imbl::Vector;
use papo_sdk::{Generation, MessageKey, Uuid};
use papo_sdk_ui::{TimelineArrivals, TimelineCatchUp, TimelineItem, TimelineReadingState};
use rune::accesskit::Action;
use rune::{Pick, Runtime};

use super::{FRAME_S, Host, message, part, rect, runtime, until_idle};
use crate::design::MessageLayout;
use crate::timeline::Seek;
use crate::timeline::rows::message_key;

/// `count` messages, each by another author than the one before, so no
/// row continues a group.
fn turns(count: u128) -> Vector<Arc<TimelineItem>> {
    (1..=count)
        .map(|n| {
            let author = if n % 2 == 0 { "ana" } else { "bia" };
            message(n, author, u32::try_from(n).unwrap() * 60, "a line of words")
        })
        .collect()
}

/// `items` with the SDK's unread marker before message `before`.
fn marked(mut items: Vector<Arc<TimelineItem>>, before: u128) -> Vector<Arc<TimelineItem>> {
    let at = items
        .iter()
        .position(|item| matches!(item.as_ref(), TimelineItem::Message { id, .. } if *id == Uuid::from_u128(before)))
        .unwrap();
    items.insert(
        at,
        Arc::new(TimelineItem::UnreadMarker {
            before: Uuid::from_u128(before),
        }),
    );
    items
}

fn overlay(arrivals: u64, first: u128, block: Option<(u128, u128)>) -> TimelineReadingState {
    TimelineReadingState {
        version: 1,
        generation: Generation::for_test(1),
        catch_up: block.map(|(start, end)| TimelineCatchUp {
            start_after_id: None,
            start_target_id: Some(Uuid::from_u128(start)),
            end_before_id: Uuid::from_u128(end),
            needs_history: false,
            seeking: false,
        }),
        arrivals: TimelineArrivals {
            count: arrivals,
            oldest_unseen: (arrivals > 0).then(|| {
                MessageKey {
                    created_at_us: 1,
                    message_id: Uuid::from_u128(first),
                }
                .to_cursor()
                .unwrap()
            }),
            live_head: None,
        },
    }
}

fn tops(rt: &Runtime<Host>, ids: std::ops::RangeInclusive<u128>) -> Vec<f32> {
    ids.map(|n| part(rt, n, "message")[1]).collect()
}

fn shows(rt: &Runtime<Host>, key: &str) -> bool {
    rt.find(key).is_some()
}

#[test]
fn the_hover_bar_draws_over_the_divider() {
    let rt = runtime(marked(turns(12), 6), MessageLayout::default());
    let row = format!("/{}/", message_key(Uuid::from_u128(6)));
    let elements = rt.elements();
    let rect_of = |ends: &str| {
        elements
            .iter()
            .find(|element| element.path.contains(&row) && element.path.ends_with(ends))
            .map_or_else(|| panic!("no {ends} on message 6"), |element| element.rect)
    };
    let bar = rect_of("/bar");
    let boundary = rect_of("/boundary");
    // The bar hangs into the gap the divider is drawn over.
    let top = bar[1].max(boundary[1]);
    let bottom = (bar[1] + bar[3]).min(boundary[1] + boundary[3]);
    assert!(
        top < bottom,
        "they cross: bar {bar:?}, divider {boundary:?}"
    );
    let x = bar[0] + bar[2] / 2.0;
    let picked = rt
        .element_at_with(x, f32::midpoint(top, bottom), Pick::new().transparent(true))
        .unwrap();
    assert!(picked.path().contains("/bar"), "on top: {}", picked.path());
}

#[test]
fn the_divider_and_the_moving_marker_move_no_row() {
    let plain = runtime(turns(12), MessageLayout::default());
    let before = tops(&plain, 1..=12);
    let mut rt = runtime(marked(turns(12), 6), MessageLayout::default());
    assert!(shows(&rt, "boundary"), "the divider shows above message 6");
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("New messages"), "it is spoken: {tree}");
    assert_eq!(tops(&rt, 1..=12), before, "drawn over the rows");
    // Read: the SDK's marker moves on, the divider holds.
    rt.update(|host, _tx| {
        let items = marked(turns(12), 10);
        host.open.items = items.clone();
        host.open.keys_version += 1;
        host.open.reading.items_changed(&items, true);
    });
    until_idle(&mut rt);
    assert_eq!(tops(&rt, 1..=12), before, "the marker moved, no row did");
    let divider = rect(&rt, "/boundary");
    let sixth = part(&rt, 6, "message");
    assert!(
        divider[1] < sixth[1] && divider[1] + divider[3] <= sixth[1] + 0.01,
        "over the gap above message 6: {divider:?} vs {sixth:?}"
    );
}

#[test]
fn down_shows_away_from_the_newest_with_its_arrivals() {
    let mut rt = runtime(turns(60), MessageLayout::default());
    assert!(!shows(&rt, "down"), "at the newest, nothing to go to");
    for _ in 0..4 {
        rt.wheel(400.0, 300.0, 500.0);
        rt.frame(FRAME_S);
    }
    until_idle(&mut rt);
    assert!(shows(&rt, "down"), "scrolled up");
    assert!(!shows(&rt, "arrivals"));
    rt.update(|host, _tx| host.open.reading.overlay_changed(overlay(3, 58, None)));
    until_idle(&mut rt);
    assert!(shows(&rt, "arrivals"), "the badge counts the arrivals");
    let tree = rt.accessibility_json().to_string();
    assert!(
        tree.contains("Go to first new message, 3 new messages"),
        "↓ says where it goes and how many came"
    );
    rt.accessibility_action("down", Action::Click, None);
    rt.frame(FRAME_S);
    assert_eq!(rt.state.controls, ["down"]);
}

#[test]
fn the_hourglass_shows_with_a_block_and_its_setting() {
    let mut rt = runtime(turns(20), MessageLayout::default());
    assert!(!shows(&rt, "hourglass"));
    rt.update(|host, _tx| {
        host.open
            .reading
            .overlay_changed(overlay(0, 0, Some((4, 9))));
    });
    until_idle(&mut rt);
    assert!(shows(&rt, "hourglass"));
    assert!(shows(&rt, "down"), "a block is left to clear");
    rt.accessibility_action("hourglass", Action::Click, None);
    rt.frame(FRAME_S);
    assert_eq!(rt.state.controls, ["hourglass"]);
    rt.update(|host, _tx| host.hourglass = false);
    until_idle(&mut rt);
    assert!(!shows(&rt, "hourglass"), "the setting is off");
    assert!(!shows(&rt, "down"), "nothing to clear without it");
}

#[test]
fn while_the_hourglass_pages_its_pill_offers_cancel() {
    let mut rt = runtime(turns(20), MessageLayout::default());
    rt.update(|host, _tx| {
        host.open
            .reading
            .overlay_changed(overlay(0, 0, Some((4, 9))));
        host.open.seek = Some(Seek::new(1).0);
    });
    // The spinner turns while it pages: no rest to wait for.
    for _ in 0..10 {
        rt.frame(FRAME_S);
    }
    assert!(shows(&rt, "seeking"));
    assert!(!shows(&rt, "hourglass"), "one seek at a time");
    rt.accessibility_action("seek-cancel", Action::Click, None);
    rt.frame(FRAME_S);
    assert_eq!(rt.state.controls, ["cancel"]);
}

#[test]
fn messages_arriving_while_unwatched_get_the_divider_at_the_bottom() {
    let mut rt = runtime(turns(12), MessageLayout::default());
    let update = |watched: bool, before: u128| {
        move |host: &mut Host, _tx: &mut rune::Tx| {
            let version = host.open.version + 1;
            let items = marked(turns(12), before);
            host.open.update(
                papo_sdk_ui::TimelineUpdate {
                    version,
                    generation: Generation::for_test(1),
                    diffs: vec![eyeball_im::VectorDiff::Reset { values: items }],
                },
                watched,
            );
        }
    };
    // At the bottom and watched: read as it comes, no divider.
    rt.update(update(true, 11));
    until_idle(&mut rt);
    assert!(!shows(&rt, "boundary"));
    // At the bottom, but the window is off screen or covered.
    rt.update(update(false, 12));
    until_idle(&mut rt);
    assert!(shows(&rt, "boundary"), "the divider waits for the reader");
}

/// The frames until the timeline rests, those that paint glass.
fn glass_until_rest(rt: &mut Runtime<Host>) -> Vec<crate::glass::tests::Painted> {
    let mut frames = Vec::new();
    for _ in 0..240 {
        let more = rt.frame(FRAME_S);
        let painted = crate::glass::tests::painted(rt);
        if !painted.slots.is_empty() {
            frames.push(painted);
        }
        if !more {
            return frames;
        }
    }
    panic!("the timeline never rests");
}

#[test]
fn down_fades_in_as_glass_over_the_rows() {
    let look = crate::design::Look::glassy(crate::design::Theme::Graphite, 0.6);
    let mut rt = super::runtime_with(turns(60), MessageLayout::default(), &look);
    rt.track_marks = true;
    rt.frame(FRAME_S);
    assert_eq!(
        crate::glass::tests::glass_isolation(&rt).0,
        0,
        "no glass at the newest"
    );
    for _ in 0..4 {
        rt.wheel(400.0, 300.0, 500.0);
    }
    let shown = glass_until_rest(&mut rt);
    crate::glass::tests::assert_fades(&shown, true, "↓ appearing");
    assert!(shows(&rt, "down"));
}
