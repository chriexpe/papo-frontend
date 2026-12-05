//! The call viewer (`docs/design.md` §17.7): one of the call's pictures over the window, or
//! everyone (its Grid), in the media viewer's shell (§14.8): black at 92 %, pills dark in every
//! theme. The left pill says whose picture it is and the call ("Hangout · Lumen · 4 in the
//! call"); the right one has the layout's dropdown (`call_arrangement`) and ✕. The call's
//! controls come along in a glass pill at the bottom centre; after a still pointer only the
//! microphone stays. The person talking, when they aren't the one on screen, shows in a 144 pt
//! tile inside the picture's bottom-right corner, 12 pt in, ringed as a talking tile is.
//!
//! Owns the viewer's look; what it shows, its keys and its timing are the shell's
//! (`shell/call_viewer.rs`), its state `call_presentation`'s, the tiles and controls
//! `call_stage`'s.

use rune::{Color, Curve, Easing, El, SurfaceFit, Transition, el, row, text};

use crate::call_video::CallVideo;
use crate::design::{
    Look, RADIUS_PILL, SPACE_LG, SPACE_MD, SPACE_SM, Surfaces, TILE_RADIUS, TILE_RING_PT,
    TYPE_CAPTION, TYPE_SMALL_MEDIUM, TileInk, VIEWER_BACKDROP_ALPHA, VIEWER_BUTTON_PT,
    VIEWER_GROW_S,
};
use crate::icons::X;
use crate::shell::Shell;
use crate::shell::call_keys::HearsCallKeys;
use crate::strings;
use crate::viewer::{CLEAR_SIDE_PT, CLEAR_TOP_PT};

/// The viewer's key: it takes the keyboard while open.
pub(crate) const CALL_VIEWER_KEY: &str = "call-viewer";
/// The room its picture or Grid fills, measured for the layout.
const ROOM_KEY: &str = "call-viewer-room";
/// The talker's tile: its width (§17.7).
pub(crate) const TALKER_WIDTH_PT: f32 = 144.0;
/// The layout button and ✕, on the right pill.
pub(crate) const VIEWER_LAYOUT_KEY: &str = "call-viewer-layout";
pub(crate) const VIEWER_CLOSE_KEY: &str = "call-viewer-close";
/// Its distance in from the picture's corner.
const TALKER_INSET_PT: f32 = 12.0;
/// The controls' distance from the window's bottom.
const CONTROLS_BOTTOM_PT: f32 = 24.0;

/// What the viewer draws, gathered by the shell.
pub(crate) struct ViewerShown {
    /// The window is full screen as the viewer is drawn: F and Escape act on what it is.
    pub(crate) window_full_screen: bool,
    /// Whose picture it is, or "Everyone in the call" on the Grid.
    pub(crate) title: String,
    /// The call: "Hangout · Lumen · 4 in the call".
    pub(crate) about: String,
    /// The layout chosen, on its button.
    pub(crate) layout: crate::call_arrangement::CallLayout,
    /// The picture (or the person's avatar), or everyone's tiles, filling the room.
    pub(crate) content: El,
    /// The talker's tile, placed in the picture's corner.
    pub(crate) talker: Option<El>,
    /// The call's controls (only the microphone once faded).
    pub(crate) controls: Option<El>,
}

/// The viewer over the window; `look` is already the always-dark one.
pub(crate) fn view(shown: ViewerShown, look: &Look) -> El {
    let label = format!("{}, {}", shown.title, shown.about);
    let window_full_screen = shown.window_full_screen;
    let room = el()
        .key(ROOM_KEY)
        .pin(
            Some(CLEAR_SIDE_PT),
            Some(CLEAR_TOP_PT),
            Some(CLEAR_SIDE_PT),
            Some(CLEAR_SIDE_PT),
        )
        .on_layout(|shell: &mut Shell, rect: [f32; 4]| {
            shell.call_viewer_measured([rect[2], rect[3]]);
        })
        .child(shown.content)
        .children(shown.talker);
    el().key(CALL_VIEWER_KEY)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .transition(Transition::identity())
        .role("dialog")
        .label(label)
        .focusable(true)
        .modal_trap()
        .hearing_call_keys()
        .on_key(move |shell: &mut Shell, key, tx| {
            shell.call_viewer_key(key, window_full_screen, tx)
        })
        .on_pointer_move_local(|shell: &mut Shell, _, tx| {
            if !shell.call_viewer_stirred(tx) {
                tx.live_only();
            }
        })
        // The black fades in and out as the media viewer's does.
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(Color::BLACK.alpha(VIEWER_BACKDROP_ALPHA))
                .transition_motion(
                    Curve::tween(VIEWER_GROW_S, Easing::EASE_OUT),
                    Curve::tween(VIEWER_GROW_S, Easing::EASE_OUT),
                )
                .a11y_hidden(),
        )
        .child(room)
        .child(top(&shown.title, &shown.about, shown.layout, look))
        .children(shown.controls.map(|controls| {
            row()
                .pin(Some(0.0), None, Some(0.0), Some(CONTROLS_BOTTOM_PT))
                .center()
                .child(
                    row()
                        .px(look.space(SPACE_MD))
                        .py(look.space(SPACE_SM))
                        .radius(look.radius(RADIUS_PILL))
                        .pill_surface(look)
                        .child(controls),
                )
        }))
}

/// The picture filling the room, fitted with bars; `avatar` while it has none.
pub(crate) fn picture(video: Option<&CallVideo>, avatar: El, look: &Look) -> El {
    let ink = TileInk::of(look);
    match video {
        Some(video) => el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .native_surface(video.surface(), SurfaceFit::Fit)
            .a11y_hidden(),
        None => el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .a11y_hidden()
            .child(avatar)
            .fill(ink.letterbox),
    }
}

/// The talker's tile in the bottom-right corner of a picture of `picture_aspect` fitted in
/// `room` (its width and height): their camera of `aspect`, or `avatar`, ringed.
pub(crate) fn talker(
    video: Option<&CallVideo>,
    aspect: f32,
    avatar: El,
    picture_aspect: f32,
    room: [f32; 2],
    look: &Look,
) -> El {
    let ink = TileInk::of(look);
    let [room_w, room_h] = room;
    // The picture's box once fitted: its right and bottom edges.
    let (picture_w, picture_h) = if room_w / room_h.max(1.0) > picture_aspect {
        (room_h * picture_aspect, room_h)
    } else {
        (room_w, room_w / picture_aspect)
    };
    let right_pt = (room_w - picture_w) / 2.0 + TALKER_INSET_PT;
    let bottom_pt = (room_h - picture_h) / 2.0 + TALKER_INSET_PT;
    let width = TALKER_WIDTH_PT;
    let height = (width / aspect).round();
    let radius = look.radius(TILE_RADIUS);
    let face = match video {
        Some(video) => el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .native_surface(video.surface(), SurfaceFit::Fit),
        None => el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(avatar),
    };
    el().pin(None, None, Some(right_pt), Some(bottom_pt))
        .size(width, height)
        .radius(radius)
        .clip_rounded(radius)
        .fill(ink.surface)
        .a11y_hidden()
        .child(face)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(radius)
                .border(TILE_RING_PT, ink.ring),
        )
}

/// The two pills at the top: whose picture and the call; the layout and ✕.
fn top(title: &str, about: &str, layout: crate::call_arrangement::CallLayout, look: &Look) -> El {
    let about_pill = row()
        .h(VIEWER_BUTTON_PT + look.space(SPACE_SM))
        .pl(look.space(SPACE_LG))
        .pr(look.space(SPACE_LG))
        .gap(look.space(SPACE_MD))
        .center_y()
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .min_w(0.0)
        .child(
            text(title.to_owned())
                .font(look.font(TYPE_SMALL_MEDIUM))
                .color(look.palette.text_primary)
                .truncate(),
        )
        .child(
            text(about.to_owned())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_secondary)
                .truncate(),
        );
    let layout_button = crate::viewer::view::button_with(
        VIEWER_LAYOUT_KEY,
        crate::shell::call_layout_menu::layout_icon(layout),
        strings::call_layout(layout),
        look,
        |shell: &mut Shell, tx| {
            shell.open_call_layout(
                crate::call_layouts::LayoutSurface::Viewer,
                None,
                VIEWER_LAYOUT_KEY.to_owned(),
                tx,
            );
        },
    );
    let actions = row()
        .h(VIEWER_BUTTON_PT + look.space(SPACE_SM))
        .px(look.space(SPACE_SM))
        .gap(look.space(SPACE_SM) / 2.0)
        .center_y()
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .child(layout_button)
        .child(crate::viewer::view::button(
            VIEWER_CLOSE_KEY,
            &X,
            strings::viewer_close(),
            look,
            Shell::close_call_viewer,
        ));
    row()
        .pin(
            Some(CLEAR_SIDE_PT),
            Some(look.space(SPACE_LG)),
            Some(CLEAR_SIDE_PT),
            None,
        )
        .items_center()
        .gap(look.space(SPACE_MD))
        .child(about_pill)
        .child(el().grow(1.0))
        .child(actions)
}
