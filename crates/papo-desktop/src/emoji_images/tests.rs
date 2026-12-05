//! The store's fetch, failure and eviction rules, decoded sizes, and lines that never grow.

use super::animations::MOVING_BYTES;
use super::*;
use crate::design::Look;

fn account() -> AccountId {
    let server = papo_sdk::ServerAddress::parse("https://emoji.invalid")
        .unwrap()
        .id();
    AccountId::new(server, Uuid::from_u128(1))
}

fn emoji(id: u128, created_at: &str) -> CustomEmoji {
    CustomEmoji {
        id: Uuid::from_u128(id),
        name: format!("e{id}"),
        format: "png".into(),
        created_at: created_at.into(),
    }
}

fn pixels() -> Pixels {
    let pixels = Pixels::new();
    pixels.set(1, 1, vec![0; 4]);
    pixels
}

/// `emojis` wanted by `account()` in a pass of their own.
fn want<'a>(
    images: &mut EmojiImages,
    emojis: impl IntoIterator<Item = &'a CustomEmoji>,
    moving: impl Fn(Uuid) -> bool,
) -> Vec<EmojiJob> {
    images.begin_pass();
    images.want(account(), emojis, moving)
}

fn still(animated: bool) -> Still {
    Still {
        pixels: pixels(),
        aspect: 1.0,
        animated,
    }
}

fn moving(bytes: u64) -> Moving {
    Moving {
        pixels: pixels(),
        bytes,
    }
}

/// `emoji` wanted, moving when `moving`, and landed as an animated still; its key and the
/// jobs the want started.
fn landed_animated(images: &mut EmojiImages, emoji: &CustomEmoji, moving: bool) -> Vec<EmojiJob> {
    let jobs = want(images, [emoji], |_| moving);
    images.landed(&jobs[0], Ok(still(true)));
    want(images, [emoji], |_| moving)
}

#[test]
fn an_animated_emoji_moves_only_in_moving_looks_once_its_animation_landed() {
    let mut images = EmojiImages::default();
    let gato = emoji(1, "t");
    let jobs = landed_animated(&mut images, &gato, true);
    assert_eq!(jobs.len(), 1, "its animation is asked for");
    assert_eq!(jobs[0].fetch, EmojiFetch::Moving);
    let key = jobs[0].key;
    let still_look = images.looks().look(key);
    assert_eq!(
        images.looks().moving(true).look(key),
        still_look,
        "its first frame until the animation lands"
    );
    assert!(images.moved(&jobs[0], Ok(moving(1024))));
    assert_eq!(
        images.looks().look(key),
        still_look,
        "still where emoji don't move"
    );
    assert_ne!(images.looks().moving(true).look(key), still_look);
}

#[test]
fn an_animation_is_asked_for_only_when_wanted_moving_and_only_once() {
    let mut images = EmojiImages::default();
    let gato = emoji(1, "t");
    assert!(
        landed_animated(&mut images, &gato, false).is_empty(),
        "still everywhere: no animation"
    );
    let flat = emoji(2, "t");
    let jobs = want(&mut images, [&flat], |_| true);
    images.landed(&jobs[0], Ok(still(false)));
    assert!(!images.wants_animation(jobs[0].key));
    assert!(
        want(&mut images, [&flat], |_| true).is_empty(),
        "a picture of one frame has no animation"
    );
    let asked = want(&mut images, [&gato], |_| true);
    assert_eq!(asked.len(), 1);
    assert!(
        want(&mut images, [&gato], |_| true).is_empty(),
        "asked once"
    );
    images.moved(&asked[0], Err(EmojiFailure::Decode));
    assert!(
        want(&mut images, [&gato], |_| true).is_empty(),
        "one that didn't animate stays still"
    );
}

#[test]
fn what_one_account_wants_moving_is_not_let_go_for_another_in_the_same_pass() {
    let mut images = EmojiImages::default();
    let other = AccountId::new(account().server(), Uuid::from_u128(2));
    // Three fill the budget.
    let each = MOVING_BYTES / 3;
    let mine: Vec<CustomEmoji> = (0..3).map(|id| emoji(id, "t")).collect();
    for one in &mine {
        let jobs = landed_animated(&mut images, one, true);
        images.moved(&jobs[0], Ok(moving(each)));
    }
    let theirs = emoji(9, "t");
    images.begin_pass();
    images.want(account(), &mine, |_| true);
    let jobs = images.want(other, [&theirs], |_| true);
    images.landed(&jobs[0], Ok(still(true)));
    images.begin_pass();
    images.want(account(), &mine, |_| true);
    assert!(
        images.want(other, [&theirs], |_| true).is_empty(),
        "no room: the first account's are moving now"
    );
    for one in &mine {
        let key = EmojiKey {
            account: account(),
            id: one.id,
        };
        assert_ne!(
            images.looks().moving(true).look(key),
            images.looks().look(key)
        );
    }
}

#[test]
fn an_animation_whose_fetch_failed_is_asked_again_after_a_reconnect() {
    let mut images = EmojiImages::default();
    let gato = emoji(1, "t");
    let jobs = landed_animated(&mut images, &gato, true);
    images.moved(&jobs[0], Err(EmojiFailure::Fetch));
    assert!(
        want(&mut images, [&gato], |_| true).is_empty(),
        "not while offline"
    );
    images.reconnected(account());
    let again = want(&mut images, [&gato], |_| true);
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].fetch, EmojiFetch::Moving);
}

#[test]
fn an_animation_for_a_re_created_emoji_is_dropped() {
    let mut images = EmojiImages::default();
    let jobs = landed_animated(&mut images, &emoji(1, "t1"), true);
    let renewed = want(&mut images, [&emoji(1, "t2")], |_| true);
    assert!(
        !images.moved(&jobs[0], Ok(moving(1024))),
        "of the old revision"
    );
    images.landed(&renewed[0], Ok(still(true)));
    let key = renewed[0].key;
    assert_eq!(
        images.looks().moving(true).look(key),
        images.looks().look(key)
    );
}

#[test]
fn a_still_landing_wanted_moving_asks_for_the_next_want() {
    let mut images = EmojiImages::default();
    let jobs = want(&mut images, [&emoji(1, "t")], |_| true);
    images.landed(&jobs[0], Ok(still(true)));
    assert!(images.wants_animation(jobs[0].key));
}

#[test]
fn past_the_budget_the_least_recently_moving_animations_go_and_those_moving_now_stay() {
    let mut images = EmojiImages::default();
    // Three fill the budget: a fourth needs one to go.
    let each = MOVING_BYTES / 3;
    let all: Vec<CustomEmoji> = (0..4).map(|id| emoji(id, "t")).collect();
    for one in &all[..3] {
        let jobs = landed_animated(&mut images, one, true);
        assert!(images.moved(&jobs[0], Ok(moving(each))));
    }
    let key = |id: &CustomEmoji| EmojiKey {
        account: account(),
        id: id.id,
    };
    let first_moving = images.looks().moving(true).look(key(&all[0]));
    // The fourth wanted moving with the second and third: the first, idle, goes.
    let jobs = want(&mut images, &all[3..], |_| true);
    images.landed(&jobs[0], Ok(still(true)));
    let asked = want(&mut images, [&all[1], &all[2], &all[3]], |_| true);
    assert_eq!(asked.len(), 1, "room made for the fourth");
    assert_ne!(
        images.looks().moving(true).look(key(&all[0])),
        first_moving,
        "the idle one shows its first frame"
    );
    images.moved(&asked[0], Ok(moving(each)));
    // All four wanted moving at once: nothing moving now is let go, so the first waits.
    let more = want(&mut images, &all, |_| true);
    assert!(more.is_empty(), "no room past the budget");
    for one in &all[1..] {
        assert_ne!(
            images.looks().moving(true).look(key(one)),
            images.looks().look(key(one)),
            "those moving keep moving"
        );
    }
}

#[test]
fn an_emoji_is_fetched_once_and_draws_when_it_lands() {
    let mut images = EmojiImages::default();
    let gato = emoji(1, "t1");
    let jobs = want(&mut images, [&gato], |_| false);
    assert_eq!(jobs.len(), 1);
    assert!(
        want(&mut images, [&gato], |_| false).is_empty(),
        "asked once"
    );
    let key = jobs[0].key;
    assert_eq!(images.looks().look(key), EmojiLook::Loading);
    assert!(images.landed(&jobs[0], Ok(still(false))));
    assert!(matches!(images.looks().look(key), EmojiLook::Ready { .. }));
}

#[test]
fn a_failed_emoji_shows_its_name_and_a_recreated_one_is_fetched_again() {
    let mut images = EmojiImages::default();
    let jobs = want(&mut images, [&emoji(1, "t1")], |_| false);
    images.landed(&jobs[0], Err(EmojiFailure::Decode));
    assert_eq!(images.looks().look(jobs[0].key), EmojiLook::Failed);
    let again = want(&mut images, [&emoji(1, "t2")], |_| false);
    assert_eq!(again.len(), 1, "a new revision is a new image");
    assert!(
        !images.landed(&jobs[0], Ok(still(false))),
        "the old fetch is stale"
    );
    assert_eq!(images.looks().look(jobs[0].key), EmojiLook::Loading);
}

#[test]
fn the_least_recently_wanted_settled_images_go_first() {
    let mut images = EmojiImages::default();
    let all: Vec<CustomEmoji> = (0..=MAX_KEPT as u128).map(|id| emoji(id, "t")).collect();
    for one in &all[..MAX_KEPT] {
        let jobs = want(&mut images, [one], |_| false);
        images.landed(&jobs[0], Ok(still(false)));
    }
    let first = EmojiKey {
        account: account(),
        id: all[0].id,
    };
    want(&mut images, [&all[MAX_KEPT]], |_| false);
    assert_eq!(images.entries.len(), MAX_KEPT);
    assert_eq!(
        images.looks().look(first),
        EmojiLook::Loading,
        "evicted: asked again when wanted"
    );
}

#[test]
fn images_wanted_now_are_never_evicted() {
    let mut images = EmojiImages::default();
    let all: Vec<CustomEmoji> = (0..MAX_KEPT as u128 + 10)
        .map(|id| emoji(id, "t"))
        .collect();
    let jobs = want(&mut images, &all, |_| false);
    for job in &jobs {
        images.landed(job, Ok(still(false)));
    }
    assert!(
        want(&mut images, &all, |_| false).is_empty(),
        "nothing asked twice, nothing flickers"
    );
}

#[test]
fn a_failed_fetch_is_asked_again_after_a_reconnect_and_a_failed_decode_is_not() {
    let mut images = EmojiImages::default();
    let (fetched, decoded) = (emoji(1, "t"), emoji(2, "t"));
    let jobs = want(&mut images, [&fetched, &decoded], |_| false);
    images.landed(&jobs[0], Err(EmojiFailure::Fetch));
    images.landed(&jobs[1], Err(EmojiFailure::Decode));
    assert_eq!(images.looks().look(jobs[0].key), EmojiLook::Failed);
    assert!(images.reconnected(account()));
    let again = want(&mut images, [&fetched, &decoded], |_| false);
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].key, jobs[0].key);
}

#[test]
fn an_emoji_the_catalog_lost_shows_its_name() {
    let mut images = EmojiImages::default();
    let key = EmojiKey {
        account: account(),
        id: Uuid::from_u128(5),
    };
    assert!(images.unknown(account(), [key.id]));
    assert_eq!(images.looks().look(key), EmojiLook::Failed);
    assert!(!images.unknown(account(), [key.id]), "said once");
}

/// The height of a line of body text holding `:gato:`, drawn as `look` when given.
fn line_height(look: Option<EmojiLook>, jumbo: bool, scale: f32) -> f32 {
    use rune::{Cx, El, Env, Runtime, col, text};
    struct State(Option<EmojiLook>, bool);
    fn view(state: &State, _: &mut Cx<State>) -> El {
        let ui = Look::new(crate::design::Theme::Graphite);
        let font = ui.font(if state.1 {
            crate::design::TYPE_JUMBO
        } else {
            crate::design::TYPE_BODY
        });
        let mut line = text("oi :gato: tudo").key("line").font(font);
        if let Some(look) = &state.0 {
            let place = EmojiPlace {
                font,
                jumbo: state.1,
                hidden: false,
            };
            if let Some(image) = inline_image(look, place, &ui) {
                line = line.inline_image(3..9, image);
            }
        }
        col().key("root").child(line)
    }
    let env = Env {
        system_dark: true,
        scale,
    };
    let mut rt = Runtime::with_text(
        State(look, jumbo),
        view,
        (600.0, 200.0),
        env,
        crate::fonts::text_system(),
    );
    rt.frame(0.0);
    rt.elements()
        .into_iter()
        .find(|element| element.path.ends_with("line"))
        .unwrap()
        .rect[3]
}

#[test]
fn an_emoji_never_grows_its_line_loading_or_drawn() {
    let image = pixels_of(64, 64);
    for (jumbo, scale) in [false, true]
        .into_iter()
        .flat_map(|jumbo| [1.0, 1.25, 1.5, 2.0, 3.0].map(|scale| (jumbo, scale)))
    {
        let plain = line_height(None, jumbo, scale);
        for look in [
            EmojiLook::Loading,
            EmojiLook::Ready {
                pixels: image.clone(),
                aspect: 1.0,
            },
            EmojiLook::Ready {
                pixels: image.clone(),
                aspect: 2.5,
            },
        ] {
            let with = line_height(Some(look.clone()), jumbo, scale);
            assert!(
                (with - plain).abs() < 0.01,
                "jumbo {jumbo} at {scale}×, {look:?}: {with} against {plain}"
            );
        }
    }
}

fn pixels_of(width: u32, height: u32) -> Pixels {
    let pixels = Pixels::new();
    pixels.set(width, height, vec![255; (width * height * 4) as usize]);
    pixels
}
