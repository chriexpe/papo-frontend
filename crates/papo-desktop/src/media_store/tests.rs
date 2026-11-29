//! What is fetched, in what order, what draws, and what is let go, from synthetic wants.

use super::*;
use papo_sdk::{AccountId, ServerAddress, Uuid};

fn key(n: u128) -> MediaKey {
    MediaKey::attachment(
        AccountId::new(
            ServerAddress::parse("https://lumen.example.invalid")
                .unwrap()
                .id(),
            Uuid::from_u128(8),
        ),
        Uuid::from_u128(n),
    )
}

/// What a row drawing picture `n` wants, with or without a server thumbnail. It draws in a box
/// so small that any thumbnail is sharp there; [`drawn_at`] gives it a real one.
fn want(n: u128, thumbnail: bool) -> Want {
    Want {
        key: key(n),
        thumbnail,
        drawn: papo_sdk_ui::MediaBox {
            width_pt: 2.0,
            height_pt: 2.0,
            fit: papo_sdk_ui::MediaFit::Letterbox,
        },
        scale: 1.0,
        hidden: false,
        box_pt: 448.0,
        box_px: 896.0,
        gif: false,
    }
}

/// `want` drawn in a `width_pt` × `height_pt` box with `fit` at 2×.
fn drawn_at(want: Want, width_pt: f32, height_pt: f32, fit: papo_sdk_ui::MediaFit) -> Want {
    Want {
        drawn: papo_sdk_ui::MediaBox {
            width_pt,
            height_pt,
            fit,
        },
        scale: 2.0,
        ..want
    }
}

/// A decoded picture `width` × `height` pixels.
fn sized(images: &rune::ImageCache, width: u32, height: u32) -> Image {
    let image = images.rgba(width, height, vec![9; (width * height * 4) as usize]);
    let _ = image.wait();
    image
}

fn images() -> rune::ImageCache {
    rune::ImageCache::new(Arc::new(|| {}))
}

/// A decoded picture `side` pixels square.
fn picture(images: &rune::ImageCache, side: u32, shade: u8) -> Image {
    let bytes = vec![shade; (side * side * 4) as usize];
    let image = images.rgba(side, side, bytes);
    let _ = image.wait();
    image
}

fn fetches(jobs: &[Job]) -> Vec<(u128, Fetch)> {
    jobs.iter()
        .map(|job| (job.key.id.as_u128(), job.fetch))
        .collect()
}

#[test]
fn a_thumbnail_as_large_as_the_box_is_enough() {
    let mut store = MediaStore::default();
    let boxed = drawn_at(want(1, true), 448.0, 336.0, papo_sdk_ui::MediaFit::Fill);
    let jobs = store.want([boxed]);
    assert_eq!(fetches(&jobs), [(1, Fetch::Thumbnail)]);
    // 1024 × 768 covers 896 × 672 device pixels.
    let jobs = store.landed(jobs[0], Some(sized(&images(), 1024, 768)), 0);
    assert!(jobs.is_empty(), "no original");
    assert!(
        store
            .view()
            .get(key(1))
            .is_some_and(|drawn| drawn.picture(false).is_some())
    );
}

#[test]
fn a_small_thumbnail_shows_while_the_original_loads() {
    let mut store = MediaStore::default();
    let boxed = drawn_at(want(1, true), 448.0, 336.0, papo_sdk_ui::MediaFit::Fill);
    let jobs = store.want([boxed]);
    let jobs = store.landed(jobs[0], Some(picture(&images(), 4, 1)), 0);
    assert_eq!(fetches(&jobs), [(1, Fetch::Original)]);
    let before = store.view().get(key(1)).map(|drawn| drawn.version);
    let jobs = store.landed(jobs[0], Some(picture(&images(), 8, 2)), 0);
    assert_eq!(jobs, Vec::<Job>::new());
    let view = store.view();
    let drawn = view.get(key(1)).expect("drawn");
    assert_ne!(Some(drawn.version), before);
    assert_eq!(drawn.picture(false).and_then(Image::size), Some([8, 8]));
}

#[test]
fn a_cropped_panorama_needs_its_original_where_a_letterbox_would_not() {
    let mut store = MediaStore::default();
    // A 1024 × 256 thumbnail in a 199 pt square cell at 2×: cropped, its height falls short.
    let cell = drawn_at(want(1, true), 199.0, 199.0, papo_sdk_ui::MediaFit::Fill);
    let jobs = store.want([cell]);
    let jobs = store.landed(jobs[0], Some(sized(&images(), 1024, 256)), 0);
    assert_eq!(fetches(&jobs), [(1, Fetch::Original)]);
    // Letterboxed, the same thumbnail meets the width.
    let boxed = drawn_at(
        want(2, true),
        199.0,
        199.0,
        papo_sdk_ui::MediaFit::Letterbox,
    );
    let jobs = store.want([cell, boxed]);
    let thumbnail = jobs
        .into_iter()
        .find(|job| job.key == key(2))
        .expect("asked");
    let jobs = store.landed(thumbnail, Some(sized(&images(), 1024, 256)), 0);
    assert!(jobs.iter().all(|job| job.key != key(2)), "no original");
}

#[test]
fn a_hidden_picture_keeps_its_thumbnail_however_small() {
    let mut store = MediaStore::default();
    let hidden = Want {
        hidden: true,
        ..drawn_at(want(1, true), 448.0, 336.0, papo_sdk_ui::MediaFit::Fill)
    };
    let jobs = store.want([hidden]);
    let jobs = store.landed(jobs[0], Some(picture(&images(), 4, 1)), 0);
    assert!(jobs.is_empty(), "it draws blurred: no original");
}

#[test]
fn without_a_thumbnail_the_original_is_fetched() {
    let mut store = MediaStore::default();
    assert_eq!(
        fetches(&store.want([want(1, false)])),
        [(1, Fetch::Original)]
    );
}

#[test]
fn four_reads_run_at_once_and_rows_that_left_are_dropped() {
    let mut store = MediaStore::default();
    let jobs = store.want((1..=5).map(|n| want(n, false)));
    assert_eq!(
        fetches(&jobs),
        (1..=4).map(|n| (n, Fetch::Original)).collect::<Vec<_>>()
    );
    // Row 5 scrolled away before its read started; row 6 came.
    let mut shown: Vec<Want> = (1..=4).map(|n| want(n, false)).collect();
    shown.push(want(6, false));
    assert!(store.want(shown).is_empty(), "every slot busy");
    let next = store.landed(jobs[0], Some(picture(&images(), 2, 1)), 0);
    assert_eq!(fetches(&next), [(6, Fetch::Original)]);
    // Row 5 returns: asked again once a slot frees.
    let next = store.landed(jobs[1], Some(picture(&images(), 2, 1)), 0);
    assert_eq!(next, Vec::<Job>::new());
    assert_eq!(
        fetches(&store.want([want(5, false), want(6, false)])),
        [(5, Fetch::Original)]
    );
}

#[test]
fn a_picture_the_sdk_does_not_hold_downloads_without_a_slot() {
    let mut store = MediaStore::default();
    let reads = store.want((1..=4).map(|n| want(n, false)));
    // None of the four is held: each turns into a download, freeing its slot.
    let mut downloads = Vec::new();
    for read in &reads {
        let jobs = store.missed(*read);
        assert_eq!(jobs[0].phase, Phase::Download);
        downloads.push(jobs[0]);
    }
    // A held picture asked now reads at once, behind no download.
    let mut shown: Vec<Want> = (1..=4).map(|n| want(n, false)).collect();
    shown.push(want(5, false));
    let jobs = store.want(shown);
    assert_eq!(fetches(&jobs), [(5, Fetch::Original)]);
    assert_eq!(jobs[0].phase, Phase::Read);
    // A download that lands is read next, in a slot.
    let jobs = store.downloaded(downloads[0]);
    assert_eq!(fetches(&jobs), [(1, Fetch::Original)]);
    assert_eq!(jobs[0].phase, Phase::Read);
    // A download whose row left is not read: nothing starts for it.
    assert_eq!(store.want([want(5, false)]), Vec::<Job>::new());
    assert_eq!(store.downloaded(downloads[1]), Vec::<Job>::new());
}

#[test]
fn a_failed_original_fails_and_retry_asks_again() {
    let mut store = MediaStore::default();
    let jobs = store.want([want(1, false)]);
    assert_eq!(store.landed(jobs[0], None, 0), Vec::<Job>::new());
    assert!(store.view().get(key(1)).is_some_and(|drawn| drawn.failed));
    let jobs = store.retry(key(1));
    assert_eq!(fetches(&jobs), [(1, Fetch::Original)]);
    assert!(store.view().get(key(1)).is_some_and(|drawn| !drawn.failed));
}

#[test]
fn a_failed_thumbnail_falls_back_on_the_original() {
    let mut store = MediaStore::default();
    let jobs = store.want([want(1, true)]);
    let jobs = store.landed(jobs[0], None, 0);
    assert_eq!(fetches(&jobs), [(1, Fetch::Original)]);
    assert!(store.view().get(key(1)).is_some_and(|drawn| !drawn.failed));
}

#[test]
fn a_gif_animates_while_it_shows_and_stays_warm_after() {
    let mut store = MediaStore::default();
    let mut gif = want(1, true);
    gif.gif = true;
    let jobs = store.want([gif]);
    store.landed(jobs[0], Some(picture(&images(), 4, 1)), 0);
    let jobs = store.show_gifs(vec![key(1)]);
    let animation = jobs
        .iter()
        .copied()
        .find(|job| job.fetch == Fetch::Animation)
        .expect("its animation is fetched");
    assert!(!store.view().animates(key(1)), "not before it decoded");
    store.landed(animation, Some(picture(&images(), 4, 2)), 1000);
    assert!(store.view().animates(key(1)));
    store.show_gifs(Vec::new());
    assert!(!store.view().animates(key(1)), "stopped off screen");
    assert!(
        store
            .view()
            .get(key(1))
            .is_some_and(|drawn| drawn.animated.is_some()),
        "kept warm"
    );
}

#[test]
fn two_gifs_showing_one_image_count_it_once() {
    const MIB: u64 = 1024 * 1024;
    // Room for both decodes' 4 MiB admission estimates and one 5 MiB image, not two.
    let mut store = MediaStore::with_budgets(Budgets {
        still_warm_bytes: u64::MAX,
        animated_warm_bytes: 0,
        animating_bytes: 9 * MIB + MIB / 2,
    });
    let gifs: Vec<Want> = (1..=2)
        .map(|n| Want {
            gif: true,
            ..want(n, true)
        })
        .collect();
    for job in store.want(gifs) {
        store.landed(job, Some(picture(&images(), 2, 1)), 0);
    }
    // The same bytes in two messages: Rune's content-addressed cache gives both one image.
    let shared = picture(&images(), 2, 2);
    let mut jobs = store.show_gifs(vec![key(1), key(2)]);
    assert_eq!(fetches(&jobs).len(), 2, "both admitted");
    while let Some(job) = jobs.pop() {
        jobs.extend(store.landed(job, Some(shared.clone()), 5 * MIB));
    }
    assert!(store.view().animates(key(1)));
    assert!(
        store.view().animates(key(2)),
        "the shared image is paid for once"
    );
}

#[test]
fn animations_past_the_budget_show_still() {
    let mut store = MediaStore::with_budgets(Budgets {
        still_warm_bytes: u64::MAX,
        animated_warm_bytes: 0,
        animating_bytes: 1500,
    });
    let gifs: Vec<Want> = (1..=2)
        .map(|n| Want {
            gif: true,
            // A thumbnail as large as the box: no original competes for the fetches.
            ..want(n, true)
        })
        .collect();
    for job in store.want(gifs.clone()) {
        store.landed(job, Some(picture(&images(), 2, 1)), 0);
    }
    let jobs = store.show_gifs(vec![key(1), key(2)]);
    for job in jobs {
        // Distinct content: two images, each counted.
        let shade = 2 + u8::try_from(job.key.id.as_u128()).unwrap();
        store.landed(job, Some(picture(&images(), 2, shade)), 1000);
    }
    assert!(store.view().animates(key(1)));
    assert!(!store.view().animates(key(2)), "past the budget");
    // Nothing animates once off screen, and none is kept warm at a zero budget.
    store.show_gifs(Vec::new());
    let view = store.view();
    assert!((1..=2).all(|n| {
        view.get(key(n))
            .is_some_and(|drawn| drawn.animated.is_none())
    }));
}

#[test]
fn stills_no_view_draws_are_let_go_past_the_budget_oldest_first() {
    // Each 8 × 8 picture counts 8 × 8 × 4 × 4 / 3 = 341 bytes.
    let mut store = MediaStore::with_budgets(Budgets {
        still_warm_bytes: 700,
        animated_warm_bytes: 0,
        animating_bytes: 0,
    });
    for n in 1..=3 {
        for job in store.want([want(n, false)]) {
            store.landed(job, Some(picture(&images(), 8, 1)), 0);
        }
    }
    store.want([want(4, false)]);
    let view = store.view();
    assert!(view.get(key(1)).is_none(), "the oldest is let go");
    assert!(view.get(key(2)).is_some() && view.get(key(3)).is_some());
}

#[test]
fn a_much_larger_box_asks_for_the_picture_again() {
    let mut store = MediaStore::default();
    let jobs = store.want([want(1, false)]);
    store.landed(jobs[0], Some(picture(&images(), 4, 1)), 0);
    let mut larger = want(1, false);
    larger.box_px = 1_400.0;
    assert_eq!(fetches(&store.want([larger])), [(1, Fetch::Original)]);
    // The old picture draws until the new one lands.
    assert!(
        store
            .view()
            .get(key(1))
            .is_some_and(|drawn| drawn.picture(false).is_some())
    );
    larger.box_px = 1_450.0;
    assert!(store.want([larger]).is_empty(), "not for a few pixels more");
}

#[test]
fn a_gif_shown_before_its_row_is_wanted_still_animates() {
    let mut store = MediaStore::default();
    assert!(
        store.show_gifs(vec![key(1)]).is_empty(),
        "nothing wants it yet"
    );
    let gif = Want {
        gif: true,
        ..want(1, true)
    };
    let jobs = store.want([gif]);
    assert!(
        fetches(&jobs).contains(&(1, Fetch::Animation)),
        "{:?}",
        fetches(&jobs)
    );
}

#[test]
fn a_fetch_running_is_not_started_twice_and_unstarted_ones_free_their_slots() {
    let mut store = MediaStore::default();
    let jobs = store.want([want(1, false), want(2, false)]);
    // Both leave view while fetching, come back: nothing starts again.
    store.want([want(3, false)]);
    assert!(
        store.want([want(1, false), want(2, false)]).is_empty(),
        "already running"
    );
    // The SDK was not there: the slots are free again.
    store.dropped(&jobs);
    assert_eq!(
        fetches(&store.want([want(1, false), want(2, false)])),
        [(1, Fetch::Original), (2, Fetch::Original)]
    );
}

#[test]
fn a_failed_animation_is_not_asked_again() {
    let mut store = MediaStore::default();
    let gif = Want {
        gif: true,
        ..want(1, true)
    };
    for job in store.want([gif]) {
        store.landed(job, Some(picture(&images(), 2, 1)), 0);
    }
    let animation = store
        .show_gifs(vec![key(1)])
        .into_iter()
        .find(|job| job.fetch == Fetch::Animation)
        .expect("asked once");
    store.landed(animation, None, 0);
    store.show_gifs(Vec::new());
    assert!(store.show_gifs(vec![key(1)]).is_empty(), "not asked again");
}

#[test]
fn a_refetch_that_fails_keeps_the_picture_it_had() {
    let mut store = MediaStore::default();
    let jobs = store.want([want(1, false)]);
    store.landed(jobs[0], Some(picture(&images(), 4, 1)), 0);
    let mut larger = want(1, false);
    larger.box_px = 1_400.0;
    let refetch = store.want([larger]);
    store.landed(refetch[0], None, 0);
    let drawn = store.view().get(key(1)).cloned().expect("drawn");
    assert!(
        !drawn.failed && drawn.picture(false).is_some(),
        "still the old picture"
    );
    assert!(
        store.want([larger]).is_empty(),
        "not asked again at the same size"
    );
}

#[test]
fn animations_request_their_box_size_and_redecode_on_growth() {
    let mut store = MediaStore::default();
    let mut gif = want(1, true);
    gif.gif = true;
    gif.box_pt = 110.0;
    gif.box_px = 220.0;
    for job in store.want([gif]) {
        store.landed(job, Some(picture(&images(), 4, 1)), 0);
    }
    let jobs = store.show_gifs(vec![key(1)]);
    let anim = jobs
        .into_iter()
        .find(|job| job.fetch == Fetch::Animation)
        .expect("animation requested");
    assert!((anim.box_pt - 110.0).abs() < 1e-3);
    store.landed(anim, Some(picture(&images(), 4, 2)), 1000);

    // Growing the box past REDECODE_GROWTH re-requests the animation at the larger size.
    gif.box_pt = 400.0;
    gif.box_px = 800.0;
    let jobs = store.want([gif]);
    let bigger = jobs
        .into_iter()
        .find(|job| job.fetch == Fetch::Animation)
        .expect("animation re-requested at larger box");
    assert!((bigger.box_pt - 400.0).abs() < 1e-3);
}

#[test]
fn pre_decode_admission_defers_over_budget_animations_and_cancels_obsolete_jobs() {
    let mut store = MediaStore::with_budgets(Budgets {
        still_warm_bytes: u64::MAX,
        animated_warm_bytes: 0,
        animating_bytes: 1_500,
    });
    let gifs: Vec<Want> = (1..=2)
        .map(|n| Want {
            gif: true,
            box_pt: 20.0,
            box_px: 20.0,
            ..want(n, true)
        })
        .collect();
    for job in store.want(gifs) {
        store.landed(job, Some(picture(&images(), 2, 1)), 0);
    }
    // First animation is admitted; second is deferred while the first's reservation fills budget.
    let jobs = store.show_gifs(vec![key(1), key(2)]);
    assert_eq!(fetches(&jobs), [(1, Fetch::Animation)]);
    // Scrolling away marks job 1 obsolete so the shell can cancel it early.
    store.show_gifs(Vec::new());
    assert_eq!(store.obsolete_in_flight(), vec![(key(1), Fetch::Animation)]);
    assert_eq!(store.cancelled(jobs[0]), Vec::<Job>::new());
    assert_eq!(store.obsolete_in_flight(), Vec::<(MediaKey, Fetch)>::new());
}

#[test]
fn warm_animations_and_stills_expire_after_their_idle_ttls() {
    let mut store = MediaStore::default();
    let gif = Want {
        gif: true,
        ..want(1, true)
    };
    for job in store.want([gif]) {
        store.landed(job, Some(picture(&images(), 4, 1)), 0);
    }
    for job in store.show_gifs(vec![key(1)]) {
        store.landed(job, Some(picture(&images(), 4, 2)), 1000);
    }
    assert!(store.view().animates(key(1)));

    // Leave view: both still and animation are now warm/idle.
    store.show_gifs(Vec::new());
    store.want([]);
    let (evicted, next_due) = store.expire_warm(10.0);
    assert!(!evicted);
    assert_eq!(next_due, Some(10.0 + budgets::WARM_ANIMATION_TTL_S));
    assert!(
        store
            .view()
            .get(key(1))
            .is_some_and(|drawn| drawn.animated.is_some() && drawn.still.is_some())
    );

    // After WARM_ANIMATION_TTL_S: warm animation expires, warm still stays until WARM_STILL_TTL_S.
    let (evicted, next_due) = store.expire_warm(10.0 + budgets::WARM_ANIMATION_TTL_S);
    assert!(evicted);
    assert_eq!(next_due, Some(10.0 + budgets::WARM_STILL_TTL_S));
    assert!(
        store
            .view()
            .get(key(1))
            .is_some_and(|drawn| drawn.animated.is_none() && drawn.still.is_some())
    );

    // After WARM_STILL_TTL_S: warm still expires too, leaving zero idle warm retention.
    let (evicted, next_due) = store.expire_warm(10.0 + budgets::WARM_STILL_TTL_S);
    assert!(evicted);
    assert_eq!(next_due, None);
    assert!(store.view().get(key(1)).is_none());
}

#[test]
fn cancelled_job_re_enqueues_if_row_or_gif_became_wanted_again() {
    // 1. Still scrolled out, cancelled while returning to view -> re-enqueued immediately.
    let mut store = MediaStore::default();
    let jobs = store.want([want(1, false)]);
    assert_eq!(fetches(&jobs), [(1, Fetch::Original)]);
    store.want([]);
    assert_eq!(store.obsolete_in_flight(), vec![(key(1), Fetch::Original)]);
    // Row scrolls back in before the cancellation update lands on the shell thread.
    assert!(store.want([want(1, false)]).is_empty(), "still in flight");
    let restarted = store.cancelled(jobs[0]);
    assert_eq!(
        fetches(&restarted),
        [(1, Fetch::Original)],
        "must re-request once cancelled slot clears"
    );

    // 2. Same race for a GIF animation.
    let mut store = MediaStore::default();
    let mut gif = want(2, true);
    gif.gif = true;
    for job in store.want([gif]) {
        store.landed(job, Some(picture(&images(), 4, 1)), 0);
    }
    let anim = store.show_gifs(vec![key(2)]);
    assert_eq!(fetches(&anim), [(2, Fetch::Animation)]);
    store.show_gifs(Vec::new());
    assert_eq!(store.obsolete_in_flight(), vec![(key(2), Fetch::Animation)]);
    assert!(store.show_gifs(vec![key(2)]).is_empty(), "still in flight");
    let restarted = store.cancelled(anim[0]);
    assert_eq!(
        fetches(&restarted),
        [(2, Fetch::Animation)],
        "showing GIF must re-request animation after cancellation"
    );
}

#[test]
fn animation_growth_during_in_flight_decode_still_triggers_redecode() {
    let mut store = MediaStore::default();
    let mut gif = want(1, true);
    gif.gif = true;
    gif.box_pt = 100.0;
    gif.box_px = 100.0;
    for job in store.want([gif]) {
        store.landed(job, Some(picture(&images(), 4, 1)), 0);
    }
    let anim = store.show_gifs(vec![key(1)]);
    assert_eq!(fetches(&anim), [(1, Fetch::Animation)]);
    assert!((anim[0].box_px - 100.0).abs() < 1e-3);

    // Box grows while the 100px animation is still in flight (the still also refetches).
    gif.box_pt = 400.0;
    gif.box_px = 400.0;
    let grow_jobs = store.want([gif]);
    assert_eq!(fetches(&grow_jobs), [(1, Fetch::Thumbnail)]);
    store.landed(grow_jobs[0], Some(picture(&images(), 4, 1)), 0);

    // When the 100px animation lands, asked_anim_px records 100px (not 400px), so landed()
    // immediately schedules a 400px redecode instead of staying blurry.
    let follow = store.landed(anim[0], Some(picture(&images(), 4, 2)), 1000);
    assert_eq!(fetches(&follow), [(1, Fetch::Animation)]);
    assert!((follow[0].box_px - 400.0).abs() < 1e-3);
}

#[test]
fn re_entering_animating_resets_warm_animation_idle_timer() {
    let mut store = MediaStore::default();
    let gif = Want {
        gif: true,
        ..want(1, true)
    };
    for job in store.want([gif]) {
        store.landed(job, Some(picture(&images(), 4, 1)), 0);
    }
    for job in store.show_gifs(vec![key(1)]) {
        store.landed(job, Some(picture(&images(), 4, 2)), 1000);
    }
    // Goes idle at t=10.
    store.show_gifs(Vec::new());
    let (evicted, _) = store.expire_warm(10.0);
    assert!(!evicted);

    // Returns to animating at t=25, then goes idle again at t=26 -> TTL must start fresh at t=26,
    // NOT evict at t=40 (10 + 30) from the stale timestamp.
    store.show_gifs(vec![key(1)]);
    assert!(store.view().animates(key(1)));
    store.show_gifs(Vec::new());
    let (evicted, due) = store.expire_warm(40.0);
    assert!(!evicted, "re-animating must clear prior anim_idle_since_s");
    assert_eq!(due, Some(40.0 + budgets::WARM_ANIMATION_TTL_S));
}
