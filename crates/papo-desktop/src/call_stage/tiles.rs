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
//! The pointer over a tile (or the keyboard in it) shows its buttons at the top right
//! (`tile_buttons`). A press on a tile, or Enter or Space on it, spotlights it, or puts everyone
//! back from the spotlit one; F opens the call viewer on it.
//!
//! Owns a tile's look and the arrangement; what each tile shows is `call::shown`'s and the
//! presenters' (`call_videos`), which tile is spotlit `call_spotlight`'s.

use papo_sdk::{CameraTransmission, ScreenTransmission, VideoKind};
use rune::{El, SurfaceFit, el, icon, row, text};

use super::Shown;
use super::StagePlace;
use super::tile_buttons::buttons;
use crate::call::pill::Problem;
use crate::call::shown::{Person, PersonAudio, Stage, YourCamera};
use crate::call_arrangement::{Arrangement, arrange, below_room, beside_room};
use crate::call_layout::{Room, layout, tile_aspect};
use crate::call_spotlight::TileKey;
use crate::call_video::CallVideo;
use crate::call_videos::VideoKey;
use crate::design::{
    FOCUS_RING_PT, Look, SPOTLIGHT_COLUMN_PT, STUCK_PICTURE_OPACITY, TILE_CHIP_GAP_PT,
    TILE_CHIP_INSET_PT, TILE_CHIP_MARK_PT, TILE_CHIP_PAD_PT, TILE_CHIP_PT, TILE_CHIP_RADIUS,
    TILE_RADIUS, TILE_RING_PT, TYPE_SMALL_MEDIUM, TileInk, tile_avatar,
};
use crate::icons::{MIC_OFF, SCREEN_SHARE, WARNING};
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

/// Minimum tile height for non-spotlit tiles in a spotlight column or row before overflowing
/// excess tiles into a "+n" summary tile so controls and avatars stay legible.
const MIN_OTHER_TILE_PT: f32 = 48.0;

/// Places `others` in a spotlight side column or bottom row (`area` is `[x, y, width, height]`),
/// capping visible tiles so each keeps at least [`MIN_OTHER_TILE_PT`] height and placing a "+n"
/// overflow tile when more remain.
fn place_others(
    shown: &Shown<'_>,
    others: &[&Tile<'_>],
    camera: YourCamera,
    area: [f32; 4],
    aspect_of: impl Fn(&Tile<'_>) -> f32,
    ink: &TileInk,
    look: &Look,
) -> Vec<El> {
    let origin = [area[0], area[1]];
    let room = Room {
        width_pt: area[2],
        height_pt: area[3],
    };
    let mut visible = others.len();
    let mut overflow = 0usize;
    if others.len() > 1 {
        let all_aspects: Vec<f32> = others.iter().map(|t| aspect_of(t)).collect();
        if layout(&all_aspects, room).height_pt < MIN_OTHER_TILE_PT {
            // Leave the last slot for the "+n" overflow tile (square aspect).
            let mut best_visible = 1usize;
            for count in (1..others.len()).rev() {
                let mut aspects: Vec<f32> = others[..count].iter().map(|t| aspect_of(t)).collect();
                aspects.push(crate::call_layout::NO_PICTURE_ASPECT);
                if layout(&aspects, room).height_pt >= MIN_OTHER_TILE_PT {
                    best_visible = count;
                    break;
                }
            }
            visible = best_visible;
            overflow = others.len() - visible;
        }
    }
    let mut aspects: Vec<f32> = others[..visible].iter().map(|t| aspect_of(t)).collect();
    if overflow > 0 {
        aspects.push(crate::call_layout::NO_PICTURE_ASPECT);
    }
    let laid = layout(&aspects, room);
    let places = laid.places(&aspects, room);
    let mut els: Vec<El> = places
        .iter()
        .take(visible)
        .zip(&others[..visible])
        .map(|(&[x, y, width, height], drawn)| {
            tile(shown, drawn, camera, [width, height], ink, look).pin(
                Some(origin[0] + x),
                Some(origin[1] + y),
                None,
                None,
            )
        })
        .collect();
    if overflow > 0
        && let Some(&[x, y, width, height]) = places.get(visible)
    {
        let radius = look.radius(TILE_RADIUS);
        let more_tile = el()
            .key("call-tiles-more")
            .size(width, height)
            .radius(radius)
            .fill(ink.surface)
            .center()
            .role("listitem")
            .label(strings::call_more(overflow))
            .child(
                text(format!("+{overflow}"))
                    .font(look.font(TYPE_SMALL_MEDIUM))
                    .color(look.palette.text_primary)
                    .a11y_hidden(),
            )
            .pin(Some(origin[0] + x), Some(origin[1] + y), None, None);
        els.push(more_tile);
    }
    els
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
    // column or row), so the keyboard stays on a tile that moves: focus follows an element's
    // path.
    let aspect_of =
        |tile: &Tile<'_>| tile_aspect(picture(shown, tile).and_then(CallVideo::picture_aspect));
    let place = |drawn: &[&Tile<'_>], room: Room, [left_pt, top_pt]: [f32; 2]| -> Vec<El> {
        let aspects: Vec<f32> = drawn.iter().map(|tile| aspect_of(tile)).collect();
        let laid = layout(&aspects, room);
        laid.places(&aspects, room)
            .into_iter()
            .zip(drawn)
            .map(|([x, y, width, height], drawn)| {
                tile(shown, drawn, camera, [width, height], &ink, look).pin(
                    Some(left_pt + x),
                    Some(top_pt + y),
                    None,
                    None,
                )
            })
            .collect()
    };
    let main: Vec<&Tile<'_>> = drawn.iter().filter(|tile| tile.spotlit).collect();
    let others: Vec<&Tile<'_>> = drawn.iter().filter(|tile| !tile.spotlit).collect();
    let spotlit_aspect = main.first().map(|tile| aspect_of(tile));
    let tiles: Vec<El> = match arrange(shown.layout, spotlit_aspect, others.len(), room) {
        Arrangement::Grid => place(&drawn.iter().collect::<Vec<_>>(), room, [0.0, 0.0]),
        // Alone, or nobody else beside or below it: the picture takes the room.
        Arrangement::Alone | Arrangement::Beside | Arrangement::Below if others.is_empty() => {
            place(&main, room, [0.0, 0.0])
        }
        Arrangement::Alone => place(&main, room, [0.0, 0.0]),
        Arrangement::Beside => {
            let mut tiles = place(&main, beside_room(room), [0.0, 0.0]);
            tiles.extend(place_others(
                shown,
                &others,
                camera,
                [
                    room.width_pt - SPOTLIGHT_COLUMN_PT,
                    0.0,
                    SPOTLIGHT_COLUMN_PT,
                    room.height_pt,
                ],
                aspect_of,
                &ink,
                look,
            ));
            tiles
        }
        Arrangement::Below => {
            let (main_room, row_room) = below_room(room);
            let mut tiles = place(&main, main_room, [0.0, 0.0]);
            tiles.extend(place_others(
                shown,
                &others,
                camera,
                [
                    0.0,
                    room.height_pt - row_room.height_pt,
                    row_room.width_pt,
                    row_room.height_pt,
                ],
                aspect_of,
                &ink,
                look,
            ));
            tiles
        }
    };
    el().key(if shown.place == StagePlace::Viewer {
        "call-viewer-tiles"
    } else {
        "call-tiles"
    })
    .size(room.width_pt.max(0.0), room.height_pt.max(0.0))
    .role("list")
    .children(tiles)
}

/// One tile to draw: whose, which of their videos, and whether it is the spotlit one.
pub(super) struct Tile<'a> {
    pub(super) key: TileKey,
    pub(super) person: &'a Person,
    pub(super) spotlit: bool,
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
    let element_key = if shown.place == StagePlace::Viewer {
        format!("viewer-{}", tile_key(key))
    } else {
        tile_key(key)
    };
    let in_viewer = shown.place == StagePlace::Viewer;
    let key_from = element_key.clone();
    let mut tile = el()
        .key(element_key.clone())
        .size(width_pt, height_pt)
        .radius(radius)
        .clip_rounded(radius)
        // No opacity entrance: its glass chips would show solid while it faded in.
        .transition(rune::Transition::identity())
        .hover_group()
        .hover_motion(
            rune::Curve::tween(crate::design::VIDEO_FADE_S, rune::Easing::EASE_OUT),
            rune::Curve::tween(crate::design::VIDEO_FADE_S, rune::Easing::EASE_OUT),
        )
        .role("button")
        .label(tile_label(&name, person, screen, shown.stage.your_share()))
        .focusable(true)
        .press_on_return()
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        // No double click for the viewer: its first press already spotlights and moves the
        // tile, so the second lands elsewhere. Full screen and F open it.
        .on_press(move |shell: &mut Shell| shell.call_tile_pressed(key))
        .on_key(move |shell: &mut Shell, typed, tx| {
            let f = typed.mods == rune::Mods::default()
                && matches!(&typed.key, rune::Key::Text(letter) if letter.eq_ignore_ascii_case("f"));
            if f && !in_viewer {
                shell.call_full_screen_pressed(key, key_from.clone(), tx);
            }
            f && !in_viewer
        });
    // No person's menu over the call viewer: none could open above it.
    if !person.you && !in_viewer {
        let anchor = element_key.clone();
        tile = tile.on_secondary_press(move |shell: &mut Shell, _, tx| {
            shell.call_tile_person_pressed(key, anchor.clone(), tx);
        });
    }
    tile = face(tile, &element_key, shown, drawn, height_pt, ink, look);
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
        .child(buttons(drawn, &element_key, own_name, in_viewer, ink));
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

/// What fills `tile`: your share's card; the picture (dimmed and said to be weak while stuck);
/// a screen's black before its first frame; or the person's avatar.
fn face(
    tile: El,
    tile_key: &str,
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
    if screen && person.you {
        return tile
            .fill(ink.surface)
            .child(centred(super::your_share::card(
                tile_key,
                shown.stage.your_share(),
                ink,
                look,
            )));
    }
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
                let words = match shown.stage {
                    Stage::Inside {
                        problem: Some(Problem::Reconnecting),
                        ..
                    } => strings::call_reconnecting(),
                    _ => strings::call_weak(),
                };
                tile.child(centred(chip(
                    Some((&WARNING, ink.chip_warning)),
                    words,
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

/// A tile's spoken name: your share as its card says it (`your_share`); a screen by whose it
/// is; a camera tile as the strip says it, or that their camera is on when nothing else is said
/// of them.
fn tile_label(
    name: &str,
    person: &Person,
    screen: bool,
    share: Option<ScreenTransmission>,
) -> String {
    if screen && person.you {
        return super::your_share::said(share).to_owned();
    }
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
