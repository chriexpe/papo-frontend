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
///
/// `opacity` is the surface's own fade (`EffectSite::opacity`, the slot's
/// `fill[3]`): Rune hands it to the lens instead of isolating the surface in
/// a layer, so the lens keeps bending the window behind it as it fades.
fn lens(data: [f32; 4], shape: Shape, opacity: f32) -> FxLayer {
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
    .opacity(opacity)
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
                instance.fill[3],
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
pub(crate) mod tests;
