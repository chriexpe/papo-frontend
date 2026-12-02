//! The shell's side of the call viewer (`docs/design.md` §17.7, §17.10): a tile's Full screen, F
//! on a focused tile, a double click on a tile, or the floating video's Full screen opens it on
//! that picture; Show everyone shows everyone in it, and a tile there (or its Full screen) shows
//! that one alone. F or F11 is the system's full screen; Escape leaves that first, then closes,
//! and closing gives the keyboard back to where the viewer opened from. Its controls fade after
//! a still pointer (a timed wake, nothing polls) and come back with any movement or key.
//!
//! Owns these hooks and what the viewer is drawn from; its look is `call_viewer`'s, its state
//! `call_presentation`'s.

use std::time::Duration;

use papo_sdk::VideoKind;
use rune::{Cx, El, Key, KeyEvent, Mods, Tx};

use super::Shell;
use crate::call::shown::Person;
use crate::call_arrangement::CallLayout;
use crate::call_layout::{Room, tile_aspect};
use crate::call_layouts::LayoutSurface;
use crate::call_presentation::VIEWER_CONTROLS_IDLE_S;
use crate::call_spotlight::{TileKey, on_stage};
use crate::call_video::CallVideo;
use crate::call_videos::VideoKey;
use crate::call_viewer::{CALL_VIEWER_KEY, TALKER_WIDTH_PT, ViewerShown, picture, talker, view};
use crate::design::{TileInk, tile_avatar};
use crate::person_avatar::person_avatar;
use crate::strings;

impl Shell {
    /// A tile's Full screen (or F, or a double click on it): the viewer opens on `tile`, from
    /// the element `from`; open already, it shows `tile` alone.
    pub(crate) fn call_full_screen_pressed(&mut self, tile: TileKey, from: String, tx: &mut Tx) {
        self.open_call_viewer(Some(tile), from, tx);
    }

    /// The stage's Full screen: the viewer on what the stage spotlights, or on everyone when it
    /// spotlights nobody (the Grid).
    pub(crate) fn call_stage_full_screen_pressed(&mut self, from: String, tx: &mut Tx) {
        // What the stage shows: its spotlight, or everyone with the Grid chosen.
        let featured = self
            .drawn_stage()
            .and_then(|drawn| self.stage_spotlight(drawn).0);
        self.open_call_viewer(featured, from, tx);
    }

    /// The viewer on `tile` (or everyone), from the element `from`; open already, it shows
    /// `tile`.
    fn open_call_viewer(&mut self, tile: Option<TileKey>, from: String, tx: &mut Tx) {
        if self.calls.presentation.viewer().is_some() {
            self.calls.presentation.view(tile);
        } else {
            let layout = self.calls.layouts.get(LayoutSurface::Viewer);
            let presentation = &mut self.calls.presentation;
            presentation.open_viewer(tile, layout, from, tx.clock());
            tx.focus(CALL_VIEWER_KEY, true);
            tx.wake_after(Duration::from_secs_f64(VIEWER_CONTROLS_IDLE_S));
        }
        self.follow_call_videos();
    }

    /// Closes the viewer, out of the full screen it took; the keyboard goes back to where it
    /// opened from.
    pub(crate) fn close_call_viewer(&mut self, tx: &mut Tx) {
        let Some(closed) = self.calls.presentation.close_viewer() else {
            return;
        };
        if closed.entered_full_screen {
            tx.set_full_screen(false);
        }
        self.follow_call_videos();
        tx.focus_when_shown(closed.from, true);
    }

    /// The viewer's keys, with the window `window_full_screen` as the viewer was drawn: F or
    /// F11 takes it full screen or back, Escape brings it back first, then closes. Any key
    /// brings the controls back.
    pub(crate) fn call_viewer_key(
        &mut self,
        key: &KeyEvent,
        window_full_screen: bool,
        tx: &mut Tx,
    ) -> bool {
        self.call_viewer_stirred(tx);
        if key.mods != Mods::default() {
            return false;
        }
        let entered = self
            .calls
            .presentation
            .viewer()
            .is_some_and(|viewer| viewer.entered_full_screen);
        let full_screen_key = match &key.key {
            Key::Function(11) => true,
            Key::Text(letter) => letter.eq_ignore_ascii_case("f"),
            _ => false,
        };
        if full_screen_key {
            // What the window is now: what the viewer asked for if it asked (the window's own
            // state flips only once the system confirms), else as drawn.
            let target = !(entered || window_full_screen);
            tx.set_full_screen(target);
            self.calls.presentation.set_viewer_full_screen(target);
            return true;
        }
        if key.key != Key::Escape {
            return false;
        }
        // Escape leaves only a full screen the viewer took and the window still has; else it
        // closes (a full screen the system left already is forgotten).
        if entered && window_full_screen {
            tx.set_full_screen(false);
            self.calls.presentation.set_viewer_full_screen(false);
        } else {
            self.calls.presentation.set_viewer_full_screen(false);
            self.close_call_viewer(tx);
        }
        true
    }

    /// The keyboard came into the viewer's controls, or left them.
    pub(crate) fn call_viewer_controls_focused(&mut self, focused: bool, tx: &mut Tx) {
        self.calls
            .presentation
            .viewer_controls_focused(focused, tx.clock());
        tx.wake_after(Duration::from_secs_f64(VIEWER_CONTROLS_IDLE_S));
    }

    /// The pointer moved in the viewer, or a key was pressed: its controls show, and fade again
    /// after a still pointer. Returns whether they had faded (the view changes).
    pub(crate) fn call_viewer_stirred(&mut self, tx: &mut Tx) -> bool {
        let faded = self.calls.presentation.viewer_stirred(tx.clock());
        // One wake at a time: the poll moves on to the later deadline a move set.
        if faded {
            tx.wake_after(Duration::from_secs_f64(VIEWER_CONTROLS_IDLE_S));
        }
        faded
    }

    /// The viewer's room was laid out at `size` (width, height).
    pub(crate) fn call_viewer_measured(&mut self, size: [f32; 2]) {
        self.calls.viewer_room = size;
    }

    /// The window's clock: the viewer's controls fade once the pointer has been still long
    /// enough. Returns whether they faded.
    pub(super) fn poll_call_viewer(&mut self, clock_s: f64, tx: &mut Tx) -> bool {
        let (faded, until_s) = self.calls.presentation.viewer_rest(clock_s);
        if let Some(until_s) = until_s {
            tx.wake_after(Duration::from_secs_f64((until_s - clock_s).max(0.05)));
        }
        faded
    }

    /// The tiles the viewer shows: its picture and the talker's, or everyone's.
    pub(super) fn call_viewer_tiles(&self) -> Vec<TileKey> {
        let Some(viewer) = self.calls.presentation.viewer() else {
            return Vec::new();
        };
        let Some(active) = self.call.active() else {
            return Vec::new();
        };
        let stage = self.call.stage(active.account, active.channel);
        let people = stage.people();
        match viewed(viewer.tile, people) {
            // Everyone's camera stays wanted beside the picture alone: the talker's corner
            // follows whoever talks without a subscription each time.
            Some((tile, _)) if viewer.layout == CallLayout::Alone => std::iter::once(tile)
                .chain(people.iter().map(|person| TileKey::camera(person.user)))
                .collect(),
            _ => on_stage(people),
        }
    }

    /// The viewer, while open.
    pub(super) fn call_viewer_view(&self, cx: &Cx<Shell>) -> Option<El> {
        let viewer = self.calls.presentation.viewer()?;
        let active = self.call.active()?;
        let look = self.dark_look(cx.system_dark());
        let stage = self.call.stage(active.account, active.channel);
        let people = stage.people();
        let (channel, server) = self.call_names(active.account, active.channel);
        let about = strings::call_viewer_about(channel, server, people.len());
        let photos = self.avatar_photos();
        let room = self.calls.viewer_room;
        let picked = viewed(viewer.tile, people);
        // The Grid, or nothing to show alone: everyone.
        let (spotlit, layout) = match picked {
            Some((tile, _)) if viewer.layout != CallLayout::Grid => (Some(tile), viewer.layout),
            _ => (None, CallLayout::Grid),
        };
        let shown = crate::call_stage::Shown {
            stage: &stage,
            account: active.account,
            channel,
            photos: &photos,
            widths: crate::call_stage::StageWidths::default(),
            videos: &self.calls.videos,
            video_height_pt: 0.0,
            spotlit,
            place: crate::call_stage::StagePlace::Viewer,
            layout,
            shrunk: false,
            chat_hidden: false,
        };
        let controls = crate::call_stage::viewer::controls(&shown, !viewer.controls_shown(), &look);
        let window_full_screen = cx.is_full_screen();
        let heading = picked.map_or_else(
            || strings::call_viewer_everyone().to_owned(),
            |(tile, person)| title_of(tile, person),
        );
        let (tile, person) = match picked {
            Some(alone) if layout == CallLayout::Alone => alone,
            _ => {
                let room = Room {
                    width_pt: room[0],
                    height_pt: room[1],
                };
                return Some(view(
                    ViewerShown {
                        window_full_screen,
                        title: heading,
                        about,
                        layout: viewer.layout,
                        content: crate::call_stage::viewer::grid(&shown, room, &look)?,
                        talker: None,
                        controls,
                    },
                    &look,
                ));
            }
        };
        let avatar = |person: &Person, height_pt: f32| {
            person_avatar(
                person.name.as_deref().unwrap_or(strings::someone()),
                photos.user(active.account, person.user),
                tile_avatar(height_pt),
                None,
                TileInk::of(&look).surface,
                &look,
            )
        };
        let video = self.picture_of(tile, person);
        let room_aspect = room[0] / room[1].max(1.0);
        let picture_aspect = video
            .and_then(CallVideo::picture_aspect)
            .unwrap_or(room_aspect);
        // Before the room's first layout there is no corner to put it in.
        let laid_out = room[0] >= 1.0 && room[1] >= 1.0;
        let talker = talking(tile, people).filter(|_| laid_out).map(|talking| {
            let video = self.picture_of(TileKey::camera(talking.user), talking);
            let aspect = tile_aspect(video.and_then(CallVideo::picture_aspect));
            let height = TALKER_WIDTH_PT / aspect;
            talker(
                video,
                aspect,
                avatar(talking, height),
                picture_aspect,
                room,
                &look,
            )
        });
        Some(view(
            ViewerShown {
                window_full_screen,
                title: heading,
                about,
                layout,
                // Your share is never your live screen, here either: its card.
                content: if tile.kind == VideoKind::Screen && person.you {
                    crate::call_stage::your_share::alone(shown.stage.your_share(), &look)
                } else {
                    picture(video, avatar(person, room[1].min(room[0])), &look)
                },
                talker,
                controls,
            },
            &look,
        ))
    }

    /// `tile`'s presenter while it has a picture: yours is your preview.
    pub(super) fn picture_of(&self, tile: TileKey, person: &Person) -> Option<&CallVideo> {
        let (key, on) = match tile.kind {
            VideoKind::Screen => (
                VideoKey::Person(tile.user, VideoKind::Screen),
                person.sharing,
            ),
            VideoKind::Camera if person.you => (VideoKey::Preview, person.camera),
            VideoKind::Camera => (
                VideoKey::Person(tile.user, VideoKind::Camera),
                person.camera,
            ),
        };
        self.calls
            .videos
            .video(key)
            .filter(|video| on && video.has_picture())
    }
}

/// The tile the viewer shows alone, and whose it is, while it is on the stage; none for the
/// Grid, or once it went (a share stopped, its person left).
fn viewed(tile: Option<TileKey>, people: &[Person]) -> Option<(TileKey, &Person)> {
    let tile = tile?;
    let person = people.iter().find(|person| person.user == tile.user)?;
    on_stage(people).contains(&tile).then_some((tile, person))
}

/// The person talking, when it isn't the one `tile` shows (nor you).
fn talking(tile: TileKey, people: &[Person]) -> Option<&Person> {
    people.iter().find(|person| {
        person.talking
            && !person.you
            && !(tile.kind == VideoKind::Camera && person.user == tile.user)
    })
}

/// What the viewer's first line says of `tile`.
fn title_of(tile: TileKey, person: &Person) -> String {
    let name = person.name.as_deref().unwrap_or(strings::someone());
    match (tile.kind, person.you) {
        (VideoKind::Screen, true) => strings::call_sharing().to_owned(),
        (VideoKind::Screen, false) => strings::call_screen_of(name),
        (VideoKind::Camera, true) => strings::call_you().to_owned(),
        (VideoKind::Camera, false) => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::fixtures::user;
    use crate::call::shown::PersonAudio;

    fn person(n: u128, talking: bool, sharing: bool) -> Person {
        Person {
            user: user(n),
            name: None,
            you: n == 1,
            talking,
            audio: PersonAudio::Heard,
            camera: true,
            sharing,
        }
    }

    #[test]
    fn the_viewer_shows_its_tile_while_it_is_on_the_stage_else_everyone() {
        let people = [person(2, false, true), person(3, false, false)];
        let screen = TileKey::screen(user(2));
        assert_eq!(
            viewed(Some(screen), &people).map(|(tile, _)| tile),
            Some(screen)
        );
        let stopped = [person(2, false, false), person(3, false, false)];
        assert!(
            viewed(Some(screen), &stopped).is_none(),
            "the share stopped"
        );
        assert!(viewed(None, &people).is_none(), "the Grid");
    }

    #[test]
    fn the_talker_shows_only_when_it_isn_t_the_one_on_screen_nor_you() {
        let people = [
            person(1, true, false),
            person(2, true, true),
            person(3, false, false),
        ];
        assert_eq!(
            talking(TileKey::camera(user(2)), &people).map(|person| person.user),
            None,
            "they are on screen, and you don't count"
        );
        assert_eq!(
            talking(TileKey::screen(user(2)), &people).map(|person| person.user),
            Some(user(2)),
            "their screen is: their face goes in the corner"
        );
    }
}
