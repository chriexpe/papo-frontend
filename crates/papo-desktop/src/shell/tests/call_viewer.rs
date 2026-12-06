//! The call viewer (`docs/design.md` §17.7): opened from a tile's Full screen, showing that picture
//! alone or everyone, its controls fading after a still pointer, Escape closing it, and the
//! videos it shows received. No SDK runs: the tests post the SDK's call views.

use papo_sdk::Uuid;
use rune::Key;

use super::FRAME_S;
use super::call_camera::{call, post, said, with_camera};
use super::calls::open_hangout;
use super::navigation::click;
use super::press;
use crate::call_arrangement::CallLayout;
use crate::call_layouts::LayoutSurface;
use crate::call_stage::viewer::{VIEWER_LEAVE_KEY, VIEWER_MIC_KEY};
use crate::call_viewer::CALL_VIEWER_KEY;

/// Picks `name`'s layout from the viewer's dropdown.
fn pick_layout(rt: &mut rune::Runtime<crate::shell::Shell>, name: &str) {
    click(rt, crate::call_viewer::VIEWER_LAYOUT_KEY);
    click(rt, &format!("call-layout-{name}"));
}

fn their_tile() -> String {
    format!("call-tile-{}", Uuid::from_u128(2))
}

#[test]
fn a_tile_s_full_screen_opens_the_viewer_on_it_and_escape_closes_it() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, true));
    assert_eq!(said(&mut inbox), ["bind 2 Camera", "interest [2]"]);
    click(&mut rt, &format!("{}-full-screen", their_tile()));
    // Placed once its room is laid out: two frames later.
    rt.frame(FRAME_S);
    rt.frame(FRAME_S);
    assert!(rt.find(CALL_VIEWER_KEY).is_some());
    assert_eq!(
        said(&mut inbox),
        Vec::<String>::new(),
        "the same video: no second subscription"
    );
    // Automatic: the picture with everyone else around it, the viewer's tiles keyed apart from
    // the stage's under it.
    let viewer_tile = format!("viewer-{}", their_tile());
    assert!(rt.find(&viewer_tile).is_some());
    assert!(rt.find(&their_tile()).is_some());
    // The picture alone: no tiles, the person in the picture.
    pick_layout(&mut rt, "alone");
    assert!(rt.find(&viewer_tile).is_none());
    // The Grid: everyone; a tile pressed there takes the picture.
    pick_layout(&mut rt, "grid");
    assert!(rt.find(&viewer_tile).is_some());
    click(&mut rt, &viewer_tile);
    let layout = rt
        .state
        .calls
        .presentation
        .viewer()
        .map(|viewer| (viewer.tile.is_some(), viewer.layout));
    assert_eq!(layout, Some((true, CallLayout::Automatic)));
    assert_eq!(
        rt.state.calls.layouts.get(LayoutSurface::Viewer),
        CallLayout::Grid,
        "the device's choice stays"
    );

    press(&mut rt, Key::Escape);
    assert!(rt.find(CALL_VIEWER_KEY).is_none());
}

#[test]
fn the_viewer_keeps_its_video_when_you_leave_the_stage_under_it() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, true));
    said(&mut inbox);
    click(&mut rt, &format!("{}-full-screen", their_tile()));
    // The window off screen receives nothing, the viewer or not.
    rt.update(|shell, tx| shell.window_visibility(false, tx));
    assert_eq!(said(&mut inbox), ["interest []"]);
    rt.update(|shell, tx| shell.window_visibility(true, tx));
    assert_eq!(said(&mut inbox), ["interest [2]"]);
}

#[test]
fn the_viewer_s_controls_fade_but_the_microphone_stays() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, true));
    click(&mut rt, &format!("{}-full-screen", their_tile()));
    // Keyed apart from the stage's controls under it.
    assert!(rt.find(VIEWER_LEAVE_KEY).is_some());
    assert!(
        rt.find(crate::call_stage::LEAVE_KEY).is_some(),
        "the stage's own"
    );
    let faded = std::cell::Cell::new(false);
    rt.update(|shell, tx| faded.set(shell.poll_call_viewer(1.0e9, tx)));
    assert!(faded.get());
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    assert!(rt.find(VIEWER_LEAVE_KEY).is_none(), "Leave faded");
    assert!(rt.find(VIEWER_MIC_KEY).is_some(), "the microphone stays");
}

/// The client's call with persons 2 to 5, every camera on but yours.
fn four_cameras() -> papo_sdk_ui::ClientCall {
    let papo_sdk_ui::ClientCall::Active(mut call) = crate::call::fixtures::active(
        super::calls::lumen(),
        7,
        super::calls::hangout(),
        papo_sdk::CallPhase::Connected,
        papo_sdk::LocalAudio::Live,
        &[2, 3, 4, 5],
        &[],
    ) else {
        unreachable!("an active call");
    };
    for participant in &mut call.participants {
        if participant.user != super::calls::lumen().user()
            && let Some(device) = participant.device.as_mut()
        {
            device.camera_on = true;
        }
    }
    papo_sdk_ui::ClientCall::Active(call)
}

/// The app in a call whose stage Automatic shows as a grid, `viewer` the viewer's saved layout.
fn automatic_grid(viewer: CallLayout) -> rune::Runtime<crate::shell::Shell> {
    let (mut rt, _inbox) = with_camera(true);
    rt.update(move |shell, _| {
        shell.calls.layouts.choose(LayoutSurface::Viewer, viewer);
    });
    open_hangout(&mut rt);
    post(&mut rt, four_cameras());
    for _ in 0..5 {
        rt.frame(FRAME_S);
    }
    let placed = rt.state.calls.places.stage.placed().expect("placed");
    assert_eq!(
        placed.plan.arrangement,
        crate::call_arrangement::Arrangement::Grid
    );
    assert_eq!(placed.spotlit, None, "a grid read from the room");
    rt
}

#[test]
fn the_stage_s_full_screen_on_an_automatic_grid_opens_the_viewer_on_everyone() {
    for saved in [CallLayout::Automatic, CallLayout::Grid] {
        let mut rt = automatic_grid(saved);
        click(&mut rt, crate::call_stage::FULL_SCREEN_KEY);
        rt.frame(FRAME_S);
        rt.frame(FRAME_S);
        let viewer = rt.state.calls.presentation.viewer().expect("open");
        assert_eq!(viewer.tile, None, "nobody pinned ({saved:?} saved)");
        assert_eq!(viewer.layout, saved, "the saved layout kept");
        let placed = rt.state.calls.places.viewer.placed().expect("placed");
        assert_eq!(placed.spotlit, None, "{placed:?}");
        assert_eq!(
            placed.plan.arrangement,
            crate::call_arrangement::Arrangement::Grid
        );
    }
}

#[test]
fn a_tile_s_full_screen_on_an_automatic_grid_still_opens_on_that_picture() {
    let mut rt = automatic_grid(CallLayout::Grid);
    click(&mut rt, &format!("{}-full-screen", their_tile()));
    rt.frame(FRAME_S);
    let viewer = rt.state.calls.presentation.viewer().expect("open");
    assert_eq!(
        viewer.tile,
        Some(crate::call_spotlight::TileKey::camera(Uuid::from_u128(2)))
    );
}
