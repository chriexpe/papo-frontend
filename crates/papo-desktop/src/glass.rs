//! Liquid glass on the floating surfaces (`docs/design.md` §5, Glass): the
//! window's compositor, which draws each glass surface as Rune's lens
//! (`rune_fx::Fx::lens`), bending what is behind it at its rim, frosting it
//! and tinting it, and otherwise draws the frame as Rune does.
//!
//! A glass surface is an `El::effect` slot marked [`GLASS_MARK`] that asks
//! for a copy of what is behind it (`effect_backdrop`); its four floats say
//! how glassy it is, its frost, and its tint colour and amount
//! ([`GlassData`]). The lens is a still image of the backdrop: nothing here
//! moves on its own, so the window rests as it does without the compositor.
//!
//! Owns the compositor and the mapping from the Glass setting to the lens;
//! which surfaces are glass is `design::Look`'s.

use rune::compose::{Compositor, DeviceKey, Frame};
use rune::render::{EffectPhase, EffectSite, KIND_EFFECT};
use rune_fx::{Fx, FxFrame, FxLayer, FxOptions, FxRenderer, FxSlot, LensParams, Rgb, Shape};

use crate::design::{GLASS_MARK, GlassData};
use crate::shell::Shell;

/// The veil of the surface's colour over the bent backdrop at full glass:
/// never thinner, so text on a pill keeps a surface to read on.
const VEIL_LEAST: f32 = 0.35;
/// At full glass, the rim's width and how far it bends, in points: a pill's
/// share of its height, and no wider on a large surface, whose corners
/// would otherwise drag what is behind them across it.
const BEVEL_MOST_PT: f32 = 14.0;
const DEPTH_MOST_PT: f32 = 18.0;
/// The rim's width and bend as shares of a small surface's shorter side.
const BEVEL_SHARE: f32 = 0.35;
const DEPTH_SHARE: f32 = 0.45;

/// The lens for one glass slot (§5, Glass), after Apple's Liquid Glass: a
/// body that shows what is behind it, bent inwards at the rim. Every term
/// starts from the solid surface at 0 and moves with `glassy`: the veil
/// of the surface's colour thins, the rim widens and bends further,
/// and the frost (Glass blur, in full at 0) eases to clear. The lens's own light (the rim's lit line
/// and sheen) stays off: on an interface it reads as a raised button
/// (Christian, 2026-11-23).
fn lens(data: [f32; 4], shape: Shape) -> FxLayer {
    let (glassy, blur_pt, word) = GlassData::unpack(data);
    let tint: Rgb = rune_fx::rgb(word);
    let g = glassy.clamp(0.0, 1.0);
    // How thin the veil is: it hides what is behind until it is nearly
    // gone, so it follows the square root and the slider's middle looks
    // half way. The frost eases linearly, so Glass blur still shows there.
    let clear = g.sqrt();
    let side = shape.rect.w.min(shape.rect.h);
    Fx::lens(LensParams {
        bevel: (side * BEVEL_SHARE).min(BEVEL_MOST_PT) * g,
        depth: (side * DEPTH_SHARE).min(DEPTH_MOST_PT) * g,
        dispersion: 0.08 * g,
        magnification: 1.0 + 0.04 * g,
        presence: 1.0,
        frost: 1.0 - g,
        frost_sigma: blur_pt.max(0.0),
        shadow: 0.0,
        rim: 0.0,
        tint,
        tint_amount: 0.0,
        veil: 1.0 - (1.0 - VEIL_LEAST) * clear,
        ..LensParams::default()
    })
    .on(shape)
}

/// The window's compositor: Rune's frame, with a lens at each glass slot.
#[derive(Default)]
pub(crate) struct GlassCompositor {
    /// The lens renderer, for the device and target format it was made
    /// on: a new device (a GPU reset, the window on another GPU) or format
    /// gets a new one.
    fx: Option<(DeviceKey, wgpu::TextureFormat, FxRenderer)>,
}

impl Compositor<Shell> for GlassCompositor {
    /// The lens is drawn from the frame's instances and what lies behind
    /// them, nothing else: a frame that builds the same instances draws the
    /// same glass, so Rune may skip it at rest as it would its own frame.
    fn draws_own(&self) -> bool {
        false
    }

    fn release_gpu(&mut self) {
        self.fx = None;
    }

    fn render(&mut self, frame: &mut Frame<'_, Shell>) {
        let (device, queue, size) = (frame.device, frame.queue, frame.size);
        let marks = &frame.rt.marks;
        let mut at: Vec<u32> = Vec::new();
        let mut layers: Vec<FxLayer> = Vec::new();
        let mut slots: Vec<FxSlot> = Vec::new();
        for (index, instance) in frame.rt.instances.iter().enumerate() {
            if instance.params[1] != KIND_EFFECT
                || marks.get(index).copied().unwrap_or(0) != GLASS_MARK
            {
                continue;
            }
            let scale = instance.params[3];
            let [left, top, width, height] = instance.rect.map(|v| v / scale);
            let radius = instance
                .radii
                .iter()
                .fold(0.0_f32, |most, r| most.max(r.abs()))
                / scale;
            #[expect(clippy::cast_possible_truncation, reason = "an instance index")]
            at.push(index as u32);
            layers.push(lens(
                instance.uv,
                Shape::rounded(left, top, width, height, radius),
            ));
            slots.push(
                FxSlot::default()
                    .scale(scale)
                    .clip(instance.clip, instance.fade),
            );
        }
        if layers.is_empty() {
            // No glass on screen (Glass at 0): Rune's own frame.
            frame.draw_ui();
            return;
        }
        let device_key = frame.device_key();
        let current = self
            .fx
            .as_ref()
            .is_some_and(|(key, format, _)| *key == device_key && *format == frame.format);
        if !current {
            let renderer = FxRenderer::new(device, frame.format, FxOptions { dither: true });
            self.fx = Some((device_key, frame.format, renderer));
        }
        let Some((_, _, fx)) = self.fx.as_mut() else {
            return;
        };
        fx.set_srgb_blend(frame.srgb_blend());
        fx.add_format(device, wgpu::TextureFormat::Rgba16Float);
        let fx_frame = FxFrame {
            viewport: [size.0, size.1],
            scale: 1.0,
            layers: &layers,
            backdrop: None,
            sources: &[],
        };
        fx.prepare_with_slots(device, queue, &fx_frame, &slots);
        let clear = frame.rt.clear_color();
        frame.ui.prepare(
            device,
            queue,
            &mut frame.rt.text.atlas,
            &frame.rt.instances,
            size,
        );
        frame.ui.draw_with_backdrop(
            frame.encoder,
            frame.target,
            clear,
            &mut |phase, site: &EffectSite<'_>| {
                let Some(layer) = at.iter().position(|index| *index == site.index) else {
                    return;
                };
                match phase {
                    EffectPhase::Backdrop(encoder) => {
                        if let Some(backdrop) = site.backdrop {
                            fx.blur_backdrop(device, queue, encoder, backdrop, layer);
                        }
                    }
                    EffectPhase::Draw(pass) => {
                        fx.draw_layer_in(pass, site.format, site.origin, layer);
                    }
                }
            },
        );
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use rune::compose::Compositor;
    use rune::render::{KIND_EFFECT, Kind};
    use rune::{Env, Runtime};

    use super::GlassCompositor;
    use crate::account_watch::Accounts;
    use crate::design::{GLASS_MARK, Theme};
    use crate::settings::RowId;
    use crate::shell::{Shell, view};

    /// Counts `(total_glass_slots, isolated_glass_slots, total_layers)` in
    /// `rt`'s painted instances. A glass slot inside an open `Kind::Layer`
    /// samples the layer's own empty offscreen target instead of the window
    /// behind it.
    /// How many glass slots the last frame painted, how many of them sat inside an isolated
    /// layer (where the lens has no backdrop and draws black), and how many layers there were.
    pub(crate) fn glass_isolation(rt: &Runtime<Shell>) -> (usize, usize, usize) {
        let mut depth = 0usize;
        let mut glass_total = 0usize;
        let mut glass_isolated = 0usize;
        let mut layers = 0usize;
        for (index, instance) in rt.instances.iter().enumerate() {
            match instance.kind() {
                Some(Kind::Layer) => {
                    depth += 1;
                    layers += 1;
                }
                Some(Kind::LayerEnd) => {
                    depth = depth.saturating_sub(1);
                }
                Some(Kind::Effect)
                    if instance.params[1] == KIND_EFFECT
                        && rt.marks.get(index).copied().unwrap_or(0) == GLASS_MARK =>
                {
                    glass_total += 1;
                    if depth > 0 {
                        glass_isolated += 1;
                    }
                }
                _ => {}
            }
        }
        (glass_total, glass_isolated, layers)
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
        // Settle the initial frame so subsequent opens are animated commits
        // where Rune's default `Transition::opacity()` would otherwise trigger.
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt
    }

    #[test]
    fn opening_settings_menu_and_jump_never_isolates_glass_slots() {
        let mut rt = running_runtime();

        // Opening Settings: glass panel and its contents land on frame 1
        // without an isolated opacity layer.
        rt.update(Shell::toggle_settings);
        rt.frame(1.0 / 60.0);
        let (glass, isolated, layers) = glass_isolation(&rt);
        assert!(glass >= 1, "settings panel must paint a glass slot");
        assert_eq!(isolated, 0, "settings glass slot must not sit in a layer");
        assert_eq!(layers, 0, "settings must not spawn isolated layers on open");

        // Opening a dropdown / context menu over Settings: both glass slots
        // stay unisolated on frame 1.
        rt.update(|shell, tx| shell.settings_choice(RowId::Theme, Theme::Graphite, tx));
        rt.frame(1.0 / 60.0);
        let (glass, isolated, layers) = glass_isolation(&rt);
        assert!(glass >= 2, "settings and menu must both paint glass slots");
        assert_eq!(isolated, 0, "menu glass slot must not sit in a layer");
        assert_eq!(layers, 0, "menu must not spawn isolated layers on open");

        // Dismissing Settings unmounts it without leaving a fading isolated
        // glass layer behind.
        rt.update(|shell, tx| {
            shell.close_menu();
            shell.dismiss_settings(tx);
        });
        rt.frame(1.0 / 60.0);
        let (glass, isolated, _) = glass_isolation(&rt);
        assert_eq!(glass, 0, "dismissed settings must unmount immediately");
        assert_eq!(isolated, 0);

        // Opening the Jump dialog (Ctrl+K): the scrim is a separate sibling, so
        // the glass card itself is never isolated on frame 1.
        rt.update(Shell::toggle_jump);
        rt.frame(1.0 / 60.0);
        let (glass, isolated, _) = glass_isolation(&rt);
        assert!(glass >= 1, "jump dialog must paint a glass slot");
        assert_eq!(isolated, 0, "jump card glass slot must not sit in a layer");
    }

    #[test]
    fn release_gpu_clears_cached_renderer() {
        let mut compositor = GlassCompositor::default();
        compositor.release_gpu();
        assert!(compositor.fx.is_none());
    }
}
