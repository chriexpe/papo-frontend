//! The video stage's tiles (`docs/design.md` §17.2): everyone's camera tile, then a tile for each
//! screen shared, laid out by `call_layout` (rows at one height, each tile shaped by its picture,
//! square without one). While a tile is spotlit it fills the stage's room and everyone else goes
//! to a 128 pt column on its right.
//!
//! A tile shows its picture only once its presenter holds a frame of the current route
//! (`CallVideo::has_picture`), fitted, never cropped; else, for a camera, the person's avatar at
//! 38 % of its height on the tile's surface (nothing says "camera off"). A screen is letterboxed
//! on black and named "{name}'s screen". Talking puts a 2 pt ring inside a camera tile's edge;
//! the name chip sits at the bottom left on dark glass, led by the microphone-off mark. A picture
//! with no frame for 2 s dims, with "Weak connection" at its centre (sound is unaffected). Your
//! tile is your camera's preview, mirrored, and says while others don't see it yet (starting) or
//! while it isn't sent for the connection's sake (paused): the camera itself is still on then.
//!
//! The pointer over a tile (or the keyboard in it) shows its buttons at the top right: Spotlight,
//! or Show everyone on the spotlit one, and More, the person's menu. A press on a tile, or Enter
//! or Space on it, spotlights it, or puts everyone back from the spotlit one. Full screen comes
//! with the call viewer (B4.3).
//!
//! Owns a tile's look and the arrangement; what each tile shows is `call::shown`'s and the
//! presenters' (`call_videos`), which tile is spotlit `call_spotlight`'s.

use papo_sdk::{CameraTransmission, VideoKind};
use rune::{El, SurfaceFit, el, icon, row, text};

use super::Shown;
use crate::call::shown::{Person, PersonAudio, YourCamera};
use crate::call_layout::{Room, layout, tile_aspect};
use crate::call_spotlight::TileKey;
use crate::call_video::CallVideo;
use crate::call_videos::VideoKey;
use crate::design::{
    FOCUS_RING_PT, Look, SPOTLIGHT_COLUMN_PT, STUCK_PICTURE_OPACITY, TILE_BUTTON_GAP_PT,
    TILE_BUTTON_ICON_PT, TILE_BUTTON_PT, TILE_CHIP_GAP_PT, TILE_CHIP_INSET_PT, TILE_CHIP_MARK_PT,
    TILE_CHIP_PAD_PT, TILE_CHIP_PT, TILE_CHIP_RADIUS, TILE_GAP_PT, TILE_RADIUS, TILE_RING_PT,
    TYPE_SMALL_MEDIUM, TileInk, tile_avatar,
};
use crate::icons::{GRID, MIC_OFF, MORE, SCREEN_SHARE, SPOTLIGHT, WARNING};
use crate::message_media::video_bar::glass;
use crate::person_avatar::person_avatar;
use crate::shell::Shell;
use crate::strings;

/// A tile's element key.
pub(crate) fn tile_key(tile: TileKey) -> String {
    match tile.kind {
        VideoKind::Screen => format!("call-screen-{}", tile.user),
        VideoKind::Camera => format!("call-tile-{}", tile.user),
    }
}

/// The tiles of `people` in `room`, spotlit or in the grid; `camera` is yours.
pub(super) fn arrangement(
    shown: &Shown<'_>,
    people: &[Person],
    camera: YourCamera,
    room: Room,
    look: &Look,
) -> El {
    let ink = TileInk::of(look);
    let tiles = crate::call_spotlight::on_stage(people);
    let drawn: Vec<Tile<'_>> = tiles
        .iter()
        .filter_map(|&key| {
            let person = people.iter().find(|person| person.user == key.user)?;
            Some(Tile {
                key,
                person,
                spotlit: shown.spotlit == Some(key),
            })
        })
        .collect();
    // Every tile is the stage's own child wherever it goes (the grid, the spotlight, the
    // column), so the keyboard stays on a tile that moves: focus follows an element's path.
    let place = |drawn: &[Tile<'_>], room: Room, left_pt: f32| -> Vec<El> {
        let aspects: Vec<f32> = drawn
            .iter()
            .map(|tile| tile_aspect(picture(shown, tile).and_then(CallVideo::picture_aspect)))
            .collect();
        let laid = layout(&aspects, room);
        laid.places(&aspects, room)
            .into_iter()
            .zip(drawn)
            .map(|([x, y, width, height], drawn)| {
                tile(shown, drawn, camera, [width, height], &ink, look).pin(
                    Some(left_pt + x),
                    Some(y),
                    None,
                    None,
                )
            })
            .collect()
    };
    let (main, others): (Vec<Tile<'_>>, Vec<Tile<'_>>) =
        drawn.into_iter().partition(|tile| tile.spotlit);
    let tiles: Vec<El> = if main.is_empty() {
        place(&others, room, 0.0)
    } else {
        let column_pt = if others.is_empty() {
            0.0
        } else {
            SPOTLIGHT_COLUMN_PT + TILE_GAP_PT
        };
        let main_room = Room {
            width_pt: room.width_pt - column_pt,
            height_pt: room.height_pt,
        };
        let column_room = Room {
            width_pt: SPOTLIGHT_COLUMN_PT,
            height_pt: room.height_pt,
        };
        let mut tiles = place(&main, main_room, 0.0);
        tiles.extend(place(
            &others,
            column_room,
            room.width_pt - SPOTLIGHT_COLUMN_PT,
        ));
        tiles
    };
    el().key("call-tiles")
        .size(room.width_pt.max(0.0), room.height_pt.max(0.0))
        .role("list")
        .children(tiles)
}

/// One tile to draw: whose, which of their videos, and whether it is the spotlit one.
struct Tile<'a> {
    key: TileKey,
    person: &'a Person,
    spotlit: bool,
}

/// The presenter of `tile`, while it has a picture to draw.
fn picture<'a>(shown: &Shown<'a>, tile: &Tile<'_>) -> Option<&'a CallVideo> {
    let (key, on) = match tile.key.kind {
        VideoKind::Screen => (
            VideoKey::Person(tile.key.user, VideoKind::Screen),
            tile.person.sharing,
        ),
        VideoKind::Camera if tile.person.you => (VideoKey::Preview, tile.person.camera),
        VideoKind::Camera => (
            VideoKey::Person(tile.key.user, VideoKind::Camera),
            tile.person.camera,
        ),
    };
    shown
        .videos
        .video(key)
        .filter(|video| on && video.has_picture())
}

/// One tile, `size` points.
fn tile(
    shown: &Shown<'_>,
    drawn: &Tile<'_>,
    camera: YourCamera,
    [width_pt, height_pt]: [f32; 2],
    ink: &TileInk,
    look: &Look,
) -> El {
    let person = drawn.person;
    let screen = drawn.key.kind == VideoKind::Screen;
    let own_name = person.name.as_deref().unwrap_or(strings::someone());
    let name = if person.you {
        strings::call_you().to_owned()
    } else if screen {
        strings::call_screen_of(own_name)
    } else {
        own_name.to_owned()
    };
    let radius = look.radius(TILE_RADIUS);
    let key = drawn.key;
    let element_key = tile_key(key);
    let mut tile = el()
        .key(element_key.clone())
        .size(width_pt, height_pt)
        .radius(radius)
        .clip_rounded(radius)
        .hover_group()
        .role("button")
        .label(tile_label(&name, person, screen))
        .focusable(true)
        .press_on_return()
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press(move |shell: &mut Shell| shell.call_tile_pressed(key));
    if !person.you {
        let anchor = element_key.clone();
        tile = tile.on_secondary_press(move |shell: &mut Shell, _, tx| {
            shell.call_tile_person_pressed(key, anchor.clone(), tx);
        });
    }
    tile = face(tile, shown, drawn, height_pt, ink, look);
    if person.you
        && !screen
        && let Some(said) = your_camera_said(camera)
    {
        tile = tile.child(centred(chip(None, said, ink.chip_ink, look).role("status")));
    }
    let mark = if screen {
        Some((&SCREEN_SHARE, ink.chip_ink))
    } else {
        person.audio.mic_off().then_some((&MIC_OFF, ink.chip_off))
    };
    tile = tile
        .child(
            el().pin(
                Some(TILE_CHIP_INSET_PT),
                None,
                None,
                Some(TILE_CHIP_INSET_PT),
            )
            .child(chip(mark, &name, ink.chip_ink, look).a11y_hidden()),
        )
        .child(buttons(drawn, &element_key, own_name, ink));
    if person.talking && !screen {
        tile = tile.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(radius)
                .border(TILE_RING_PT, ink.ring)
                .a11y_hidden(),
        );
    }
    tile
}

/// What fills `tile`: the picture (dimmed and said to be weak while stuck), a screen's black
/// before its first frame, or the person's avatar.
fn face(
    tile: El,
    shown: &Shown<'_>,
    drawn: &Tile<'_>,
    height_pt: f32,
    ink: &TileInk,
    look: &Look,
) -> El {
    let person = drawn.person;
    let key = drawn.key;
    let screen = key.kind == VideoKind::Screen;
    let own_name = person.name.as_deref().unwrap_or(strings::someone());
    let stuck = |key| shown.videos.stuck(key);
    match picture(shown, drawn) {
        Some(video) => {
            let video_key = match (screen, person.you) {
                (false, true) => VideoKey::Preview,
                _ => VideoKey::Person(key.user, key.kind),
            };
            let stuck = stuck(video_key);
            let picture = el()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .native_surface(video.surface(), SurfaceFit::Fit)
                .opacity(if stuck { STUCK_PICTURE_OPACITY } else { 1.0 })
                .a11y_hidden();
            let tile = tile.fill(ink.letterbox).child(picture);
            // Not a status: the stage's own line says a weak connection once, not each tile.
            if stuck {
                tile.child(centred(chip(
                    Some((&WARNING, ink.chip_warning)),
                    strings::call_weak(),
                    ink.chip_warning,
                    look,
                )))
            } else {
                tile
            }
        }
        // A screen without its picture yet: black, as it will be letterboxed.
        None if screen => tile.fill(ink.letterbox),
        None => tile.fill(ink.surface).child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .a11y_hidden()
                .child(person_avatar(
                    own_name,
                    shown.photos.user(shown.account, person.user),
                    tile_avatar(height_pt),
                    None,
                    ink.surface,
                    look,
                )),
        ),
    }
}

/// The tile's buttons at its top right, shown while the pointer or the keyboard is on it:
/// Spotlight (Show everyone on the spotlit tile), then More, the person's menu (not on yours).
fn buttons(drawn: &Tile<'_>, element_key: &str, name: &str, ink: &TileInk) -> El {
    let key = drawn.key;
    let (mark, words) = if drawn.spotlit {
        (&GRID, strings::call_show_everyone().to_owned())
    } else {
        (&SPOTLIGHT, strings::call_spotlight(name))
    };
    let spotlight = tile_button(format!("{element_key}-spotlight"), mark, &words, ink)
        .on_press(move |shell: &mut Shell| shell.call_tile_pressed(key));
    let more = (!drawn.person.you).then(|| {
        let more_key = format!("{element_key}-more");
        let anchor = more_key.clone();
        tile_button(more_key, &MORE, &strings::call_person_menu(name), ink).on_press_tx(
            move |shell: &mut Shell, tx| shell.call_tile_person_pressed(key, anchor.clone(), tx),
        )
    });
    row()
        .pin(
            None,
            Some(TILE_CHIP_INSET_PT),
            Some(TILE_CHIP_INSET_PT),
            None,
        )
        .gap(TILE_BUTTON_GAP_PT)
        .group_opacity(0.0, 1.0)
        .child(spotlight)
        .children(more)
}

/// A 28 pt dark glass button with `mark`, named `words`.
fn tile_button(key: String, mark: &'static rune::Icon, words: &str, ink: &TileInk) -> El {
    glass(
        el().key(key)
            .size(TILE_BUTTON_PT, TILE_BUTTON_PT)
            .radius(TILE_BUTTON_PT / 4.0)
            .center()
            .role("button")
            .label(words)
            .focusable(true)
            .press_on_return()
            .child(
                icon(mark, TILE_BUTTON_ICON_PT)
                    .color(ink.chip_ink)
                    .a11y_hidden(),
            ),
    )
}

/// `child` at the tile's centre.
fn centred(child: El) -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .child(child)
}

/// What your tile says of your camera, while it says anything: starting (nobody sees it yet),
/// or paused for the connection (still on, capture open, not sent).
fn your_camera_said(camera: YourCamera) -> Option<&'static str> {
    if !camera.on {
        return None;
    }
    match camera.transmission? {
        CameraTransmission::Starting => Some(strings::call_camera_starting()),
        CameraTransmission::SuspendedForBandwidth => Some(strings::call_camera_paused()),
        _ => None,
    }
}

/// A tile's spoken name: a screen by whose it is; a camera tile as the strip says it, or that
/// their camera is on when nothing else is said of them.
fn tile_label(name: &str, person: &Person, screen: bool) -> String {
    if screen {
        return name.to_owned();
    }
    match person.audio {
        PersonAudio::Heard if !person.talking && person.camera => strings::call_person_camera(name),
        _ => strings::call_person(name, person.talking, person.audio),
    }
}

/// A chip on dark glass: `mark` in its colour, then `words` in `colour`.
fn chip(
    mark: Option<(&'static rune::Icon, rune::Color)>,
    words: &str,
    colour: rune::Color,
    look: &Look,
) -> El {
    glass(
        row()
            .h(TILE_CHIP_PT)
            .px(TILE_CHIP_PAD_PT)
            .gap(TILE_CHIP_GAP_PT)
            .center_y()
            .radius(look.radius(TILE_CHIP_RADIUS))
            .children(mark.map(|(mark, mark_colour)| {
                icon(mark, TILE_CHIP_MARK_PT)
                    .color(mark_colour)
                    .a11y_hidden()
            }))
            .child(
                text(words.to_owned())
                    .font(look.font(TYPE_SMALL_MEDIUM))
                    .color(colour)
                    .max_lines(1),
            ),
    )
}
