//! The video stage's tiles (`docs/design.md` §17.2): everyone in the call in a grid, 8 pt apart,
//! as many columns as fit (two side by side, up to four two by two, then three a row), each tile
//! 16 : 9 and as large as the stage allows.
//!
//! A tile shows its person's picture only once their presenter holds a frame of the current
//! route (`CallVideos::has_picture`), else their avatar at 38 % of its height on the tile's
//! surface: nothing says "camera off". Talking puts a 2 pt ring inside its edge; the name chip
//! sits at the bottom left on dark glass, led by the microphone-off mark. Your tile is your
//! camera's preview, mirrored, and says in a chip at its centre while others don't see it yet
//! (starting) or while it isn't sent for the connection's sake (paused): the camera itself is
//! still on then.
//!
//! Owns the grid's geometry and a tile's look; what each tile shows is `call::shown`'s and the
//! presenters' (`call_videos`).

use papo_sdk::{CameraTransmission, VideoKind};
use rune::{El, SurfaceFit, col, el, icon, row, text};

use super::Shown;
use crate::call::shown::{Person, PersonAudio, YourCamera};
use crate::call_videos::VideoKey;
use crate::design::{
    Look, TILE_ASPECT, TILE_CHIP_GAP_PT, TILE_CHIP_INSET_PT, TILE_CHIP_MARK_PT, TILE_CHIP_PAD_PT,
    TILE_CHIP_PT, TILE_CHIP_RADIUS, TILE_GAP_PT, TILE_RADIUS, TILE_RING_PT, TYPE_SMALL_MEDIUM,
    TileInk, tile_avatar,
};
use crate::icons::MIC_OFF;
use crate::message_media::video_bar::glass;
use crate::person_avatar::person_avatar;
use crate::strings;

/// The grid's room: its width and height in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Room {
    pub(super) width_pt: f32,
    pub(super) height_pt: f32,
}

/// How many tiles a row takes for `count` people: one alone, two side by side, up to four two
/// by two, then three a row.
fn columns(count: usize) -> usize {
    match count {
        0 | 1 => 1,
        2..=4 => 2,
        _ => 3,
    }
}

/// The largest 16 : 9 tile `count` tiles fit `room` with, as width and height in points.
fn tile_size(count: usize, room: Room) -> [f32; 2] {
    let columns = columns(count);
    let rows = count.div_ceil(columns).max(1);
    #[expect(
        clippy::cast_precision_loss,
        reason = "a few columns and rows of tiles"
    )]
    let (columns, rows) = (columns as f32, rows as f32);
    let by_width = (room.width_pt - (columns - 1.0) * TILE_GAP_PT) / columns;
    let by_height = (room.height_pt - (rows - 1.0) * TILE_GAP_PT) / rows * TILE_ASPECT;
    let width_pt = by_width.min(by_height).max(0.0).floor();
    [width_pt, (width_pt / TILE_ASPECT).floor()]
}

/// The tiles of `people`, centred in `room`; `camera` is yours.
pub(super) fn grid(
    shown: &Shown<'_>,
    people: &[Person],
    camera: YourCamera,
    room: Room,
    look: &Look,
) -> El {
    let ink = TileInk::of(look);
    let size = tile_size(people.len(), room);
    let rows = people.chunks(columns(people.len())).map(|row_people| {
        row().gap(TILE_GAP_PT).children(
            row_people
                .iter()
                .map(|person| tile(shown, person, camera, size, &ink, look)),
        )
    });
    col()
        .key("call-tiles")
        .w_full()
        .h_full()
        .center()
        .gap(TILE_GAP_PT)
        .role("list")
        .children(rows)
}

/// One person's tile, `size` points.
fn tile(
    shown: &Shown<'_>,
    person: &Person,
    camera: YourCamera,
    [width_pt, height_pt]: [f32; 2],
    ink: &TileInk,
    look: &Look,
) -> El {
    let key = if person.you {
        VideoKey::Preview
    } else {
        VideoKey::Person(person.user, VideoKind::Camera)
    };
    let own_name = person.name.as_deref().unwrap_or(strings::someone());
    let name = if person.you {
        strings::call_you()
    } else {
        own_name
    };
    let radius = look.radius(TILE_RADIUS);
    let picture = shown
        .videos
        .video(key)
        .filter(|video| person.camera && video.has_picture());
    let mut tile = el()
        .key(format!("call-tile-{}", person.user))
        .size(width_pt, height_pt)
        .radius(radius)
        .clip_rounded(radius)
        .role("listitem")
        .label(tile_label(name, person));
    tile = match picture {
        Some(video) => tile.fill(ink.letterbox).child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .native_surface(video.surface(), SurfaceFit::Fill)
                .a11y_hidden(),
        ),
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
    };
    if person.you
        && let Some(said) = your_camera_said(camera)
    {
        tile = tile.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .child(chip(None, said, ink, look).role("status")),
        );
    }
    tile = tile.child(
        el().pin(
            Some(TILE_CHIP_INSET_PT),
            None,
            None,
            Some(TILE_CHIP_INSET_PT),
        )
        .child(name_chip(name, person.audio, ink, look).a11y_hidden()),
    );
    if person.talking {
        tile = tile.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(radius)
                .border(TILE_RING_PT, ink.ring)
                .a11y_hidden(),
        );
    }
    tile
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

/// A tile's spoken name: as the strip says it, or that their camera is on when nothing else is
/// said of them.
fn tile_label(name: &str, person: &Person) -> String {
    match person.audio {
        PersonAudio::Heard if !person.talking && person.camera => strings::call_person_camera(name),
        _ => strings::call_person(name, person.talking, person.audio),
    }
}

/// The name chip: the microphone-off mark (also while their sound is off), then the name.
fn name_chip(name: &str, audio: PersonAudio, ink: &TileInk, look: &Look) -> El {
    let mark = audio.mic_off().then_some(&MIC_OFF);
    chip(mark, name, ink, look)
}

/// A chip on dark glass: `mark` in washed `danger`, then `words`.
fn chip(mark: Option<&'static rune::Icon>, words: &str, ink: &TileInk, look: &Look) -> El {
    glass(
        row()
            .h(TILE_CHIP_PT)
            .px(TILE_CHIP_PAD_PT)
            .gap(TILE_CHIP_GAP_PT)
            .center_y()
            .radius(look.radius(TILE_CHIP_RADIUS))
            .children(mark.map(|mark| {
                icon(mark, TILE_CHIP_MARK_PT)
                    .color(ink.chip_off)
                    .a11y_hidden()
            }))
            .child(
                text(words.to_owned())
                    .font(look.font(TYPE_SMALL_MEDIUM))
                    .color(ink.chip_ink)
                    .max_lines(1),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(width_pt: f32, height_pt: f32) -> Room {
        Room {
            width_pt,
            height_pt,
        }
    }

    #[test]
    fn people_go_one_two_two_by_two_then_three_a_row() {
        assert_eq!(
            [1, 2, 3, 4, 5, 9].map(columns),
            [1, 2, 2, 2, 3, 3],
            "columns for 1, 2, 3, 4, 5 and 9 people"
        );
    }

    #[test]
    fn tiles_are_as_large_as_the_room_allows_at_16_9() {
        // Wide and short: the height decides.
        assert_eq!(tile_size(1, room(1000.0, 180.0)), [320.0, 180.0]);
        // Narrow and tall: the width decides, with one gap between two.
        assert_eq!(tile_size(2, room(328.0, 600.0)), [160.0, 90.0]);
        // Four: two rows of two.
        let [width_pt, height_pt] = tile_size(4, room(800.0, 260.0));
        assert!(2.0 * height_pt + TILE_GAP_PT <= 260.0);
        assert!(2.0 * width_pt + TILE_GAP_PT <= 800.0);
        assert_eq!(height_pt, 126.0);
        // No room: no tile, never a negative one.
        assert_eq!(tile_size(3, room(0.0, 0.0)), [0.0, 0.0]);
    }
}
