//! The glass surfaces in the painted frame, headless: a surface's lens fades with it
//! (`effect_applies_opacity`) outside any isolated layer, so it bends the window behind it all
//! the way in and out, and the window rests once the fades end.

use rune::compose::Compositor;
use rune::render::{KIND_EFFECT, Kind};
use rune::{Env, Runtime};

use super::GlassCompositor;
use crate::account_watch::Accounts;
use crate::design::{GLASS_MARK, Theme};
use crate::settings::RowId;
use crate::shell::{Shell, view};

const FRAME_S: f64 = 1.0 / 60.0;

/// How many glass slots the last frame painted, how many of them sat inside an isolated
/// layer (where the lens has no backdrop and draws black), and how many layers there were.
pub(crate) fn glass_isolation<S>(rt: &Runtime<S>) -> (usize, usize, usize) {
    let frame = painted(rt);
    let isolated = frame.slots.iter().filter(|slot| slot.1).count();
    (frame.slots.len(), isolated, frame.layers)
}

/// The glass of one painted frame.
#[derive(Debug)]
pub(crate) struct Painted {
    /// Each glass slot's own opacity, as the compositor applies it to its lens, and whether
    /// the slot sits inside an isolated layer.
    pub(crate) slots: Vec<(f32, bool)>,
    layers: usize,
}

impl Painted {
    /// The faintest glass on screen: the one fading, when one is.
    fn faintest(&self) -> f32 {
        self.slots.iter().map(|slot| slot.0).fold(1.0, f32::min)
    }

    /// Glass fading on its own inside a layer: Rune would have isolated it from the window.
    pub(crate) fn fading_isolated(&self) -> usize {
        self.slots
            .iter()
            .filter(|(opacity, isolated)| *isolated && *opacity < 1.0)
            .count()
    }
}

/// The glass `rt` painted last (`rt.track_marks` on).
pub(crate) fn painted<S>(rt: &Runtime<S>) -> Painted {
    let mut depth = 0usize;
    let mut frame = Painted {
        slots: Vec::new(),
        layers: 0,
    };
    for (index, instance) in rt.instances.iter().enumerate() {
        match instance.kind() {
            Some(Kind::Layer) => {
                depth += 1;
                frame.layers += 1;
            }
            Some(Kind::LayerEnd) => depth = depth.saturating_sub(1),
            Some(Kind::Effect)
                if instance.params[1] == KIND_EFFECT
                    && rt.marks.get(index).copied().unwrap_or(0) == GLASS_MARK =>
            {
                frame.slots.push((instance.fill[3], depth > 0));
            }
            _ => {}
        }
    }
    frame
}

fn running_runtime() -> Runtime<Shell> {
    let mut shell = Shell::default();
    shell.accounts_changed(Accounts {
        saved: 1,
        signed_out: Vec::new(),
    });
    let mut rt = Runtime::with_text(
        shell,
        view,
        (1000.0, 700.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
        crate::fonts::text_system(),
    );
    rt.on_key = Some(Shell::on_key);
    rt.track_marks = true;
    // Past the first frame, so what opens next is an animated commit.
    rt.frame(0.0);
    rt.frame(FRAME_S);
    rt
}

/// The frames until the window rests (at most two seconds' worth), each frame's glass.
fn until_rest(rt: &mut Runtime<Shell>) -> Vec<Painted> {
    let mut frames = Vec::new();
    for _ in 0..120 {
        let more = rt.frame(FRAME_S);
        frames.push(painted(rt));
        if !more {
            return frames;
        }
    }
    panic!("the window never rests: {frames:?}");
}

/// In every frame the glass fading on its own stays out of layers, so it bends the window
/// (glass inside a fading surface, such as a preview's pills, fades in that surface's layer
/// over what the surface drew under it); the faintest glass grows (`rising`) or shrinks,
/// frame by frame; it starts part way and ends at full (or gone).
pub(crate) fn assert_fades(frames: &[Painted], rising: bool, what: &str) {
    assert!(
        frames.iter().all(|frame| frame.fading_isolated() == 0),
        "{what}: a fading lens sat in a layer: {frames:?}"
    );
    let faintest: Vec<f32> = frames.iter().map(Painted::faintest).collect();
    assert!(
        faintest[0] < 1.0,
        "{what}: the lens carries the fade itself (else it lands whole, or Rune fades it in a \
         layer away from the window): {faintest:?}"
    );
    let steady = faintest.windows(2).all(|pair| {
        if rising {
            pair[1] >= pair[0]
        } else {
            pair[1] <= pair[0] || (pair[1] - 1.0).abs() < f32::EPSILON
        }
    });
    assert!(steady, "{what}: the fade runs one way: {faintest:?}");
    if rising {
        assert!(
            (faintest[faintest.len() - 1] - 1.0).abs() < f32::EPSILON,
            "{what}: it settles whole: {faintest:?}"
        );
    }
}

#[test]
fn settings_a_menu_and_the_jump_card_fade_with_their_own_lens_out_of_layers() {
    let mut rt = running_runtime();
    let before = glass_isolation(&rt).0;

    rt.update(Shell::toggle_settings);
    let opening = until_rest(&mut rt);
    assert_fades(&opening, true, "Settings opening");
    assert!(glass_isolation(&rt).0 > before, "Settings paints glass");

    let with_settings = glass_isolation(&rt).0;
    rt.update(|shell, tx| shell.settings_choice(RowId::Theme, Theme::Graphite, tx));
    let menu = until_rest(&mut rt);
    assert_fades(&menu, true, "a menu over Settings opening");
    assert!(
        glass_isolation(&rt).0 > with_settings,
        "the menu paints glass"
    );

    rt.update(|shell, _tx| shell.close_menu());
    let menu_closing = until_rest(&mut rt);
    assert_fades(&menu_closing, false, "the menu closing");
    assert_eq!(glass_isolation(&rt).0, with_settings, "the menu is gone");

    // Settings' holder stays, so the panel is what leaves: it fades out with its own lens.
    rt.update(Shell::dismiss_settings);
    let closing = until_rest(&mut rt);
    assert_fades(&closing, false, "Settings closing");
    assert_eq!(glass_isolation(&rt).0, before, "Settings is gone");

    rt.update(Shell::toggle_jump);
    let jump = until_rest(&mut rt);
    assert_fades(&jump, true, "the jump card opening");
    rt.update(|shell, _tx| shell.close_jump());
    let jump_closing = until_rest(&mut rt);
    assert_fades(&jump_closing, false, "the jump card closing");
    assert_eq!(glass_isolation(&rt).0, before, "the jump card is gone");
}

#[test]
fn glass_at_zero_opens_solid_and_reduced_motion_crossfades_glass() {
    let mut rt = running_runtime();
    rt.update(|shell, tx| {
        let appearance = crate::appearance::Appearance {
            glass: 0.0,
            ..crate::appearance::Appearance::default()
        };
        shell.set_appearance(appearance, tx);
    });
    until_rest(&mut rt);
    rt.update(Shell::toggle_settings);
    let solid = until_rest(&mut rt);
    assert!(
        solid.iter().all(|frame| frame.slots.is_empty()),
        "Glass at 0 draws no lens: {solid:?}"
    );

    // Rune's Reduce Motion turns presence motion into a crossfade; the glass crossfades as it
    // fades, out of layers.
    let mut rt = running_runtime();
    rt.reduced_motion = true;
    rt.update(Shell::toggle_settings);
    assert_fades(
        &until_rest(&mut rt),
        true,
        "Settings opening under reduced motion",
    );
}

#[test]
fn release_gpu_clears_cached_renderer() {
    let mut compositor = GlassCompositor::default();
    compositor.release_gpu();
    assert!(compositor.fx.is_none());
}
