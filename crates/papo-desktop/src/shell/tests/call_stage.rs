//! The video stage in the shell, headless (`docs/design.md` §17.2): spotlight and its presses, a
//! screen share received and spotlit by itself, a picture that gets stuck, and the stage's
//! Weak and Reconnecting line. No SDK runs: the tests post the SDK's call views and frames
//! themselves.

use std::time::{Duration, Instant};

use papo_sdk::Uuid;
use papo_sdk_ui::ClientCall;
use rune::Runtime;

use super::call_camera::{
    call, frame_to, poll_until_changed, post, said, their_frame, with_camera,
};
use super::calls::{lumen, open_hangout};
use super::composer::channel_id;
use super::navigation::click;
use super::{FRAME_S, Shell, press, tree};
use crate::channel_pane::channel_key;
use rune::Key;

/// The client's call with person 2 sharing their screen (camera off).
fn sharing_call(attempt: u64) -> ClientCall {
    let ClientCall::Active(mut view) = call(attempt, false, false) else {
        unreachable!("an active call");
    };
    for participant in &mut view.participants {
        if participant.user == Uuid::from_u128(2)
            && let Some(device) = participant.device.as_mut()
        {
            device.screen_sharing = true;
        }
    }
    ClientCall::Active(view)
}

fn width_of(rt: &Runtime<Shell>, key: &str) -> f32 {
    rt.presented(key).expect("the tile").0[2]
}

#[test]
fn a_press_spotlights_a_tile_and_the_others_go_to_the_column() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, true, true));
    let theirs = format!("call-tile-{}", Uuid::from_u128(2));
    let yours = format!("call-tile-{}", lumen().user());
    // The Grid: nobody featured until a press.
    pick_stage_layout(&mut rt, "grid");
    let before = width_of(&rt, &yours);
    assert!(before > 128.5, "the grid: {before}");
    click(&mut rt, &theirs);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    assert!(
        width_of(&rt, &yours) <= 128.5,
        "the others: the 128 pt column"
    );
    assert!(width_of(&rt, &theirs) > 128.5, "the spotlit one: the stage");
    // Again: everyone back.
    click(&mut rt, &theirs);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    assert!((width_of(&rt, &yours) - before).abs() < 1.0);
}

#[test]
fn return_on_a_tile_spotlights_it() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, true, true));
    let theirs = format!("call-tile-{}", Uuid::from_u128(2));
    let yours = format!("call-tile-{}", lumen().user());
    pick_stage_layout(&mut rt, "grid");
    let focus = theirs.clone();
    // Pressed in the same change: in a headless run the composer's field takes the keyboard
    // back at the next one.
    rt.update(move |_, tx| tx.focus(focus.clone(), true));
    press(&mut rt, Key::Enter);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    assert!(
        width_of(&rt, &yours) <= 128.5,
        "spotlit from the keyboard: the others in the column"
    );
}

#[test]
fn a_person_s_menu_from_their_screen_closes_when_the_share_stops() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, sharing_call(7));
    let more = format!("call-screen-{}-more", Uuid::from_u128(2));
    click(&mut rt, &more);
    assert!(rt.state.nav.menu.is_some());
    assert!(rt.find(crate::call_card::person_menu::VOLUME_KEY).is_some());
    post(&mut rt, call(7, true, true));
    rt.frame(FRAME_S);
    assert!(
        rt.find(crate::call_card::person_menu::VOLUME_KEY).is_none(),
        "its anchor went with the share"
    );
}

#[test]
fn a_screen_share_is_received_takes_the_spotlight_and_is_named_for_whose_it_is() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, sharing_call(7));
    assert_eq!(said(&mut inbox), ["bind 2 Screen", "interest [2]"]);
    let screen = format!("call-screen-{}", Uuid::from_u128(2));
    let tree_now = tree(&rt);
    assert!(
        tree_now.contains("p2's screen") || tree_now.contains("u2's screen"),
        "{tree_now}"
    );
    let placed = rt.state.calls.places.stage.placed().expect("placed");
    assert_eq!(
        placed.spotlit,
        Some(crate::call_spotlight::TileKey::screen(Uuid::from_u128(2))),
        "the newest share is spotlit"
    );
    assert!(width_of(&rt, &screen) > 0.0);
    // Their camera is off and they are quiet: no tile of their own, an avatar in the row.
    assert!(
        rt.find(&format!("call-tile-{}", Uuid::from_u128(2)))
            .is_none()
    );
    assert!(
        rt.find(&format!("call-row-{}", Uuid::from_u128(2)))
            .is_some()
    );
}

#[test]
fn a_picture_with_no_frame_for_2_s_says_weak_connection_and_a_wake_is_asked_for() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, true));
    rt.update(|shell, tx| {
        shell.poll_call_videos(0.0, tx);
    });
    their_frame(&mut rt, 64, 36);
    poll_until_changed(&mut rt);
    assert!(!tree(&rt).contains("Weak connection"));
    assert!(
        rt.state.calls.stuck_wake_s.is_some(),
        "a wake for when it would stick"
    );

    rt.state.instants = || Instant::now() + Duration::from_secs(3);
    let changed = std::cell::Cell::new(false);
    rt.update(|shell, tx| changed.set(shell.poll_call_videos(0.0, tx)));
    assert!(changed.get());
    rt.frame(FRAME_S);
    assert!(tree(&rt).contains("Weak connection"), "{}", tree(&rt));
}

#[test]
fn a_still_screen_is_never_called_weak() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, sharing_call(7));
    rt.update(|shell, tx| {
        shell.poll_call_videos(0.0, tx);
    });
    frame_to(&mut rt, papo_sdk::VideoKind::Screen, 64, 36);
    poll_until_changed(&mut rt);
    // A slide nobody touches sends no frame: that says nothing about the connection.
    rt.state.instants = || Instant::now() + Duration::from_secs(30);
    rt.update(|shell, tx| {
        shell.poll_call_videos(0.0, tx);
    });
    rt.frame(FRAME_S);
    assert!(!tree(&rt).contains("Weak connection"), "{}", tree(&rt));
}

#[test]
fn the_video_stage_says_reconnecting_over_a_weak_connection() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    let ClientCall::Active(mut view) = call(7, false, true) else {
        unreachable!("an active call");
    };
    view.connection_quality = Some(papo_sdk::ConnectionQuality::Weak);
    post(&mut rt, ClientCall::Active(view.clone()));
    let tree_now = tree(&rt);
    assert!(tree_now.contains("Weak connection"), "{tree_now}");

    view.transport = papo_sdk::MediaTransportState::Disconnected;
    post(&mut rt, ClientCall::Active(view));
    let tree_now = tree(&rt);
    assert!(tree_now.contains("Reconnecting…"), "{tree_now}");
    assert!(!tree_now.contains("Weak connection"), "Reconnecting wins");
}

fn height_of(rt: &Runtime<Shell>, key: &str) -> f32 {
    rt.presented(key).expect("the stage").0[3]
}

#[test]
fn the_stage_s_edge_drags_its_height_for_the_channel_and_escape_puts_it_back() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, true));
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    let stage = crate::call_stage::STAGE_KEY;
    let before = height_of(&rt, stage);
    let (x, y) = super::navigation::center(&rt, "call-stage-edge");
    let drag = |rt: &mut Runtime<Shell>, by: f32| {
        rt.pointer_down(x, y);
        rt.frame(FRAME_S);
        for step in 1..=4 {
            #[expect(clippy::cast_precision_loss, reason = "a few small steps")]
            rt.pointer_move(x, y + by * step as f32 / 4.0);
            rt.frame(FRAME_S);
        }
    };
    drag(&mut rt, 60.0);
    rt.pointer_up(x, y + 60.0);
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    let dragged = height_of(&rt, stage);
    assert!(
        (dragged - (before + 60.0)).abs() <= 1.0,
        "{before} then {dragged}"
    );
    let channel = rt
        .state
        .shown_call_channel()
        .expect("the call channel")
        .channel;
    assert!(
        rt.state
            .calls
            .stage_heights
            .share(crate::call_stage_heights::StageAt::Channel(channel))
            .is_some(),
        "kept for the channel"
    );

    // A cancelled drag puts it back.
    let (x, y) = super::navigation::center(&rt, "call-stage-edge");
    rt.pointer_down(x, y);
    rt.frame(FRAME_S);
    rt.pointer_move(x, y + 40.0);
    rt.frame(FRAME_S);
    press(&mut rt, Key::Escape);
    rt.pointer_up(x, y + 40.0);
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    assert!((height_of(&rt, stage) - dragged).abs() <= 1.0);
}

fn pick_stage_layout(rt: &mut Runtime<Shell>, name: &str) {
    click(rt, crate::call_stage::LAYOUT_KEY);
    click(rt, &format!("call-layout-{name}"));
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
}

#[test]
fn people_below_puts_everyone_else_in_a_row_under_the_spotlit_picture() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, true, true));
    let theirs = format!("call-tile-{}", Uuid::from_u128(2));
    let yours = format!("call-tile-{}", lumen().user());
    // Their camera is the featured one: below puts you under it.
    pick_stage_layout(&mut rt, "below");
    let spotlit = rt.presented(&theirs).expect("theirs").0;
    let other = rt.presented(&yours).expect("yours").0;
    assert!(
        other[1] >= spotlit[1] + spotlit[3],
        "under it: {spotlit:?} then {other:?}"
    );
    assert_eq!(
        rt.state
            .calls
            .layouts
            .get(crate::call_layouts::LayoutSurface::Stage),
        crate::call_arrangement::CallLayout::Below
    );
}

#[test]
fn the_call_shown_here_features_a_picture_offers_the_grid_and_spotlights_from_it() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, true, true));
    click(&mut rt, &channel_key(&channel_id(1)));
    // A layout from the pill's picker shows the call here in it.
    click(&mut rt, "call-pill-view");
    click(&mut rt, "call-layout-automatic");
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    let theirs = format!("call-tile-{}", Uuid::from_u128(2));
    let yours = format!("call-tile-{}", lumen().user());
    assert!(
        width_of(&rt, &yours) <= 128.5,
        "one picture, the others beside"
    );
    // The pill's view button holds the layouts while the call is shown here.
    click(&mut rt, "call-pill-view");
    click(&mut rt, "call-layout-grid");
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    let grid = width_of(&rt, &yours);
    assert!(grid > 128.5, "the grid: {grid}");
    // A press spotlights there too.
    click(&mut rt, &theirs);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    assert!(width_of(&rt, &yours) <= 128.5);
}

#[test]
fn the_rows_scrolled_under_the_stage_do_not_light_through_it() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, false));
    rt.update(|shell, _tx| {
        let key = shell.shown_call_channel().unwrap();
        let me = key.account.user();
        let items = (1..=40)
            .map(|n| super::replying::item(n, me, &format!("message {n}"), None))
            .collect();
        shell.tabs.show(Some(key), false);
        *shell.tabs.shown_mut().unwrap() = crate::timeline::OpenTimeline::loaded(key, items);
    });
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    let [x, y, _, h] = rt
        .presented(crate::call_stage::STAGE_KEY)
        .expect("the stage")
        .0;
    let under = |rt: &Runtime<Shell>| {
        rt.elements().into_iter().any(|element| {
            element
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("message"))
                && element.rect[1] < y + h
                && element.rect[1] + element.rect[3] > y
        })
    };
    assert!(under(&rt), "rows scrolled under the stage");
    rt.pointer_move(x + 200.0, y + h / 2.0);
    for _ in 0..10 {
        rt.frame(FRAME_S);
    }
    let lit: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|element| element.hover > 0.0)
        .filter_map(|element| element.key)
        .filter(|key| key.starts_with("message"))
        .collect();
    assert_eq!(lit, Vec::<String>::new());
}

#[test]
fn a_tile_s_layouts_spotlight_it_as_chosen() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, true, true));
    let theirs = format!("call-tile-{}", Uuid::from_u128(2));
    let yours = format!("call-tile-{}", lumen().user());
    click(&mut rt, &format!("{theirs}-layouts"));
    click(&mut rt, "call-layout-below");
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    let [_, their_y, _, their_h] = rt.presented(&theirs).expect("theirs").0;
    let [_, your_y, _, _] = rt.presented(&yours).expect("yours").0;
    assert!(
        your_y >= their_y + their_h,
        "the others below the spotlit tile"
    );
    assert_eq!(
        rt.state
            .calls
            .layouts
            .get(crate::call_layouts::LayoutSurface::Stage),
        crate::call_arrangement::CallLayout::Below
    );
}

#[test]
fn the_stage_s_full_screen_opens_the_viewer() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, true, true));
    click(&mut rt, crate::call_stage::FULL_SCREEN_KEY);
    assert!(rt.find(crate::call_viewer::CALL_VIEWER_KEY).is_some());
}

#[test]
fn a_crowded_stage_grows_until_its_tiles_are_usable() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, true, true));
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    let stage = crate::call_stage::STAGE_KEY;
    let few = height_of(&rt, stage);
    let others: Vec<u128> = (2..=14).collect();
    let ClientCall::Active(mut crowded) = crate::call::fixtures::active(
        lumen(),
        7,
        super::calls::hangout(),
        papo_sdk::CallPhase::Connected,
        papo_sdk::LocalAudio::Live,
        &others,
        &[],
    ) else {
        unreachable!("an active call");
    };
    for participant in &mut crowded.participants {
        if let Some(device) = participant.device.as_mut() {
            device.camera_on = true;
        }
    }
    post(&mut rt, ClientCall::Active(crowded));
    // Spotlit, the others go to the 128 pt column: too small for 13 at the default height.
    let theirs = format!("call-tile-{}", Uuid::from_u128(2));
    click(&mut rt, &theirs);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    let crowded_pt = height_of(&rt, stage);
    assert!(crowded_pt > few + 1.0, "{few} then {crowded_pt}");
}

#[test]
fn the_pill_s_layout_picker_holds_picture_in_picture_and_stays_the_picker() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, true, true));
    click(&mut rt, &channel_key(&channel_id(1)));
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    // Left with their camera on: the video floats. The picker stays the picker.
    click(&mut rt, "call-pill-view");
    for layout in ["automatic", "grid", "beside", "below"] {
        assert!(
            rt.find(&format!("call-layout-{layout}")).is_some(),
            "{layout}"
        );
    }
    assert!(rt.find("call-view-video").is_some());
    click(&mut rt, "call-view-video");
    assert_eq!(
        rt.state.calls.presentation.elsewhere(),
        crate::call_presentation::Elsewhere::Pill,
        "picture in picture turned off from the picker"
    );
    click(&mut rt, "call-pill-view");
    click(&mut rt, "call-layout-below");
    assert_eq!(
        rt.state.calls.presentation.elsewhere(),
        crate::call_presentation::Elsewhere::Here
    );
}

#[test]
fn leaving_a_video_call_s_channel_shows_what_the_setting_says() {
    use crate::call_presentation::Elsewhere;
    use crate::shell::SettingChoice;
    use crate::voice_settings::LeavingShows;
    for (leaving, shows) in [
        (LeavingShows::Pill, Elsewhere::Pill),
        (LeavingShows::PictureInPicture, Elsewhere::Video),
        (LeavingShows::Here, Elsewhere::Here),
    ] {
        let (mut rt, _inbox) = with_camera(true);
        rt.update(move |shell, tx| {
            shell.settings_chosen(SettingChoice::LeavingCall(leaving), tx);
        });
        open_hangout(&mut rt);
        post(&mut rt, call(7, false, true));
        click(&mut rt, &channel_key(&channel_id(1)));
        assert_eq!(
            rt.state.calls.presentation.elsewhere(),
            shows,
            "{leaving:?}"
        );
    }
}

#[test]
fn the_leaving_choice_shows_only_with_the_floating_pill() {
    use crate::shell::SettingChoice;
    use crate::voice_settings::CallControls;
    let (mut rt, _inbox) = with_camera(true);
    rt.update(Shell::open_voice_settings);
    rt.frame(FRAME_S);
    let row = crate::settings::RowId::LeavingCall.key();
    assert!(rt.find(&row).is_some());
    rt.update(|shell, tx| {
        shell.settings_chosen(SettingChoice::CallControls(CallControls::AboveAccount), tx);
    });
    rt.frame(FRAME_S);
    assert!(rt.find(&row).is_none());
}

/// The call with `count` people, every camera on, shown here in `layout` (from the pill's
/// picker): the stage's height, and its tiles' smallest and largest heights.
fn here_in(count: u128, layout: &str) -> (f32, f32, f32) {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    let others: Vec<u128> = (2..=count).collect();
    let ClientCall::Active(mut crowded) = crate::call::fixtures::active(
        lumen(),
        7,
        super::calls::hangout(),
        papo_sdk::CallPhase::Connected,
        papo_sdk::LocalAudio::Live,
        &others,
        &[],
    ) else {
        unreachable!("an active call");
    };
    for participant in &mut crowded.participants {
        if let Some(device) = participant.device.as_mut() {
            device.camera_on = true;
        }
    }
    post(&mut rt, ClientCall::Active(crowded));
    click(&mut rt, &channel_key(&channel_id(1)));
    click(&mut rt, "call-pill-view");
    click(&mut rt, &format!("call-layout-{layout}"));
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    let heights: Vec<f32> = rt
        .elements()
        .into_iter()
        .filter(|element| {
            element.key.as_deref().is_some_and(|key| {
                key.starts_with("call-tile-") && key.len() == "call-tile-".len() + 36
            })
        })
        .map(|element| element.rect[3])
        .collect();
    let smallest = heights.iter().copied().fold(f32::INFINITY, f32::min);
    let largest = heights.iter().copied().fold(0.0, f32::max);
    (
        height_of(&rt, crate::call_stage::STAGE_KEY),
        smallest,
        largest,
    )
}

#[test]
fn shown_here_the_layout_picked_is_usable_growing_the_stage_when_it_must() {
    // Four below, one of them in the avatar row: the stage grows until the picture is 240 pt
    // over a row of faces at least the smallest tile (72 pt).
    let (stage_pt, faces_pt, picture_pt) = here_in(4, "below");
    assert!(stage_pt > 360.0, "{stage_pt}");
    assert!(
        faces_pt >= 72.0 && picture_pt >= 240.0,
        "{faces_pt} {picture_pt}"
    );
    // Eight beside: the stage grows until the column holds every video received (§17.2, §17.12:
    // it grows first), each face at least the smallest tile.
    let (stage_pt, faces_pt, _) = here_in(8, "beside");
    assert!(stage_pt > 360.0, "{stage_pt}");
    assert!(faces_pt >= 72.0, "{faces_pt}");
    // A grid of sixteen cameras: as many tiles as are received, the rest in the row.
    let (stage_pt, faces_pt, _) = here_in(16, "grid");
    assert!(
        (stage_pt - 360.0).abs() < 1.0 && faces_pt >= 72.0,
        "{stage_pt} {faces_pt}"
    );
}

#[test]
fn picture_in_picture_goes_back_to_the_pill_when_the_last_video_ends() {
    use crate::call_presentation::Elsewhere;
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, true));
    click(&mut rt, &channel_key(&channel_id(1)));
    assert_eq!(rt.state.calls.presentation.elsewhere(), Elsewhere::Video);
    post(&mut rt, call(7, false, false));
    assert_eq!(
        rt.state.calls.presentation.elsewhere(),
        Elsewhere::Pill,
        "nothing to show"
    );
}

#[test]
fn a_camera_coming_on_while_you_are_elsewhere_brings_what_leaving_would() {
    use crate::call_presentation::Elsewhere;
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, false));
    click(&mut rt, &channel_key(&channel_id(1)));
    assert_eq!(
        rt.state.calls.presentation.elsewhere(),
        Elsewhere::Pill,
        "a voice call"
    );
    post(&mut rt, call(7, false, true));
    assert_eq!(rt.state.calls.presentation.elsewhere(), Elsewhere::Video);
}

#[test]
fn joining_a_call_with_video_on_while_elsewhere_pops_nothing_up() {
    use crate::call_presentation::Elsewhere;
    let (mut rt, _inbox) = with_camera(true);
    click(&mut rt, &channel_key(&channel_id(1)));
    // The first look at a call is a baseline, not a camera coming on.
    post(&mut rt, call(7, false, true));
    assert_eq!(rt.state.calls.presentation.elsewhere(), Elsewhere::Pill);
}

#[test]
fn stage_edge_resizes_and_resets_from_the_keyboard() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, true));
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    let before = height_of(&rt, crate::call_stage::STAGE_KEY);
    rt.update(|shell, tx| {
        // Finish hangout's draft load as the SDK does so the composer attaches `on_edit` and
        // releases focus when focus moves to the stage resize edge.
        shell.composer.loaded(
            crate::timeline::TimelineKey {
                account: lumen(),
                channel: super::calls::hangout(),
            },
            papo_sdk_ui::message_content::DecodedComposerMentions {
                text: String::new(),
                bindings: Vec::new(),
            },
            None,
            false,
            Vec::new(),
        );
        tx.focus("call-stage-edge", true);
    });
    rt.frame(FRAME_S);
    press(&mut rt, Key::Down);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    let taller = height_of(&rt, crate::call_stage::STAGE_KEY);
    assert!(taller > before + 10.0, "before={before}, taller={taller}");
    press(&mut rt, Key::Up);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    let back = height_of(&rt, crate::call_stage::STAGE_KEY);
    assert!((back - before).abs() < 4.0, "before={before}, back={back}");
    press(&mut rt, Key::Down);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    press(&mut rt, Key::Enter);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    let reset = height_of(&rt, crate::call_stage::STAGE_KEY);
    assert!(
        (reset - before).abs() < 4.0,
        "before={before}, reset={reset}"
    );
    press(&mut rt, Key::Down);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    assert!(height_of(&rt, crate::call_stage::STAGE_KEY) > before + 10.0);
    press(&mut rt, Key::Text("0".to_owned()));
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    let reset_zero = height_of(&rt, crate::call_stage::STAGE_KEY);
    assert!(
        (reset_zero - before).abs() < 4.0,
        "before={before}, reset_zero={reset_zero}"
    );
}

#[test]
fn tile_full_screen_names_participant_and_remote_share_announces_politely() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, true));
    // Transition remote user 2 into sharing within the same call attempt.
    post(&mut rt, sharing_call(7));
    let tree_now = tree(&rt);
    assert!(
        tree_now.contains("Full screen u2"),
        "expected participant-named Full screen button: {tree_now}"
    );
    assert!(
        tree_now.contains("is sharing a screen."),
        "expected polite live-region screen-share announcement: {tree_now}"
    );
}

#[test]
fn stuck_picture_says_reconnecting_while_call_is_reconnecting() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    let ClientCall::Active(mut view) = call(7, false, true) else {
        unreachable!("an active call");
    };
    post(&mut rt, ClientCall::Active(view.clone()));
    rt.update(|shell, tx| {
        shell.poll_call_videos(0.0, tx);
    });
    their_frame(&mut rt, 64, 36);
    poll_until_changed(&mut rt);
    view.transport = papo_sdk::MediaTransportState::Disconnected;
    post(&mut rt, ClientCall::Active(view));
    rt.state.instants = || Instant::now() + Duration::from_secs(3);
    rt.update(|shell, tx| {
        shell.poll_call_videos(0.0, tx);
    });
    rt.frame(FRAME_S);
    let tree_now = tree(&rt);
    assert!(tree_now.contains("Reconnecting"), "{tree_now}");
    assert!(!tree_now.contains("Weak connection"), "{tree_now}");
}

#[test]
fn call_notice_stays_visible_while_settings_panel_is_open() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, false));
    click(&mut rt, crate::settings::SETTINGS_BUTTON_KEY);
    assert!(rt.find(crate::settings::SETTINGS_KEY).is_some());
    let ClientCall::Active(mut view) = call(7, false, false) else {
        unreachable!("an active call");
    };
    view.warnings = vec![papo_sdk::CallWarning::MicrophoneUnavailable];
    post(&mut rt, ClientCall::Active(view));
    rt.frame(FRAME_S);
    assert!(rt.find(crate::notice::NOTICE_KEY).is_some());
    assert_eq!(
        rt.state.notice.as_ref().map(|n| rt.state.notice_at(n).key),
        Some(crate::settings::SETTINGS_KEY)
    );
}

#[test]
fn a_crowd_around_a_share_waits_in_the_avatar_row_not_in_tiny_tiles() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    let others: Vec<u128> = (2..=16).collect();
    let ClientCall::Active(mut active) = crate::call::fixtures::active(
        lumen(),
        7,
        super::calls::hangout(),
        papo_sdk::CallPhase::Connected,
        papo_sdk::LocalAudio::Live,
        &others,
        &[],
    ) else {
        unreachable!("an active call");
    };
    active.participants[1].device = Some(papo_sdk::VoiceDeviceState {
        muted: false,
        camera_on: false,
        screen_sharing: true,
        screen_audio: false,
    });
    post(&mut rt, ClientCall::Active(active));
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    // Fifteen with the camera off and nobody talking earn no tile (§17.12): the share takes
    // the picture, and they wait in the avatar row instead of shrinking into tiny tiles.
    assert!(rt.find("call-row").is_some(), "{}", tree(&rt));
    let smallest_pt = crate::design::SCALE_STAGE
        .smallest_pt
        .min(crate::design::SCALE_HERE.smallest_pt);
    for element in rt.elements() {
        let Some(key) = element.key.as_deref() else {
            continue;
        };
        let id = key
            .strip_prefix("call-tile-")
            .or_else(|| key.strip_prefix("call-screen-"));
        if id.is_some_and(|id| Uuid::parse_str(id).is_ok()) {
            assert!(
                element.rect[3] >= smallest_pt - 0.5,
                "{key}: {:?}",
                element.rect
            );
        }
    }
}
