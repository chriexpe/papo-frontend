//! Voice and video's preview of what others see (`docs/design.md` §17.9): a 16 : 9 box, then
//! "What others see", its line and Test camera. The camera turns on only while the test runs
//! (pressed, never by itself when the page opens) and its picture is drawn as others see it, the
//! right way round; until a frame comes, and when the test ends, your avatar stands in.
//!
//! Owns the row's look and what its button asks for; running the test is the shell's
//! (`shell/camera_test.rs`).

use rune::{El, SurfaceFit, col, el, row, text};

use super::chip::{Tone, chip};
use super::rows::{CameraPreview, Row};
use crate::design::settings::{ROW_INSET_PT, ROW_PADDING};
use crate::design::{
    Look, SPACE_LG, SPACE_MD, SPACE_SM, TILE_ASPECT, TILE_RADIUS, TYPE_BODY_MEDIUM, TYPE_CAPTION,
    TileInk, tile_avatar,
};
use crate::person_avatar::person_avatar;
use crate::shell::Shell;
use crate::strings;

/// The preview's width, in points (the mock's).
const PREVIEW_WIDTH_PT: f32 = 256.0;
/// The words beside the preview, at most this wide.
const WORDS_MAX_PT: f32 = 300.0;

/// The row: the preview, then its title, line and Test camera or Stop the test.
pub(super) fn view(setting: &Row, preview: &CameraPreview, look: &Look) -> El {
    let ink = TileInk::of(look);
    let height_pt = (PREVIEW_WIDTH_PT / TILE_ASPECT).round();
    let radius = look.radius(TILE_RADIUS);
    let mut picture = el()
        .key("settings-camera-preview")
        .size(PREVIEW_WIDTH_PT, height_pt)
        .radius(radius)
        .clip_rounded(radius)
        .a11y_hidden();
    picture = match &preview.picture {
        Some(surface) => picture.fill(ink.letterbox).child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .native_surface(surface, SurfaceFit::Fill),
        ),
        None => picture.fill(ink.surface).center().child(person_avatar(
            &preview.name,
            None,
            tile_avatar(height_pt),
            None,
            ink.surface,
            look,
        )),
    };
    let (word, press): (&str, fn(&mut Shell, &mut rune::Tx)) = if preview.testing {
        (strings::settings_stop_test(), |shell, _tx| {
            shell.stop_camera_test();
        })
    } else {
        (strings::settings_test_camera(), |shell, _tx| {
            shell.start_camera_test();
        })
    };
    let button = chip(
        "settings-test-camera".to_owned(),
        word,
        word,
        Tone::Plain,
        press,
        look,
    );
    let mut words = col()
        .max_w(WORDS_MAX_PT)
        .min_w(0.0)
        .shrink()
        .gap(look.space(SPACE_SM))
        .child(
            text(setting.title.clone())
                .font(look.font(TYPE_BODY_MEDIUM))
                .color(look.palette.text_primary),
        );
    if let Some(sub) = &setting.sub {
        words = words.child(
            text(sub.clone())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_muted),
        );
    }
    words = words.child(el().pt(look.space(SPACE_SM)).child(button));
    row()
        .key(setting.id.key())
        .w_full()
        .py(look.space(ROW_PADDING))
        .px(ROW_INSET_PT)
        .gap(look.space(SPACE_LG))
        .center_y()
        .role("group")
        .label(setting.title.clone())
        .child(picture)
        .child(words.gap(look.space(SPACE_MD)))
}
