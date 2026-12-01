//! Which hardware video encoders automatic selection may use. Every encoder selection (the
//! camera's in `video_encoder.rs`; slice C's screen encoder too) asks [`allows`] before trying a
//! hardware encoder, so an excluded one never creates an encoding context and selection falls
//! back to the software encoder for the negotiated codec. Hardware decoding is not affected.
//!
//! Excluded for now: radeonsi's VA encoders, and VA encoders whose implementation can't be
//! identified. On an RX 7900 XTX (Navi 31, VCN 4.0.0), Mesa 26.3.1, linux-firmware 20261019,
//! Linux 7.3.6, GStreamer 1.28.9, a `vah264enc` that changed size while playing hung the GPU's
//! video engine, in an isolated pipeline and in a full call (VCN page faults, `vcn_unified_0`
//! ring timeouts and resets, once a full GPU reset; 2026-12-01). A size change destroys the
//! encode context before creating the next, so the process has none open for a moment;
//! reims-vgpu's U27 reports the same hang on a Radeon 780M (Mesa 26.2.6), also for a session
//! begun after the previous call's closed, which a second call in the same process would do.
//! Workarounds that keep a context open passed in isolation but weren't validated in calls, and
//! one size for an encoder's life adapts badly (at a fixed 720p `vah264enc` put out ~2 Mb/s when
//! asked for 140 kb/s), so the encoder is not used. The defective layer (Mesa's VA frontend or
//! radeonsi, the VCN firmware, amdgpu) isn't identified, so nothing here names a GPU model, a VCN
//! generation or a version. Remove the exclusion once the upstream report's reproducer (a live
//! resize of `vah264enc`, then consecutive encode sessions in one process) passes on the Mesa and
//! firmware the app ships with.
//!
//! How a VA encoder is identified: by the kernel driver of the render node it opens (the `path`
//! of the VA display it posts when made ready, read through sysfs), an allow-list. The VA
//! implementation itself (`gst_va_display_get_implementation`) has no safe binding here, and the
//! display's `description` is cut from the vendor string before the driver's name ("AMD Radeon
//! RX 7900 XTX"), so neither decides. Mesa's VA drivers are one library choosing the GPU driver
//! from the device, and radeonsi runs on `amdgpu`, `radeon` and, in virtual machines,
//! `virtio_gpu`. GStreamer takes only Mesa's, Intel's i965 and Intel's iHD VA drivers (others need
//! `GST_VA_ALL_DRIVERS`), and Mesa has no VA driver for Intel's kernel drivers, so a VA encoder on
//! `i915` or `xe` runs an Intel driver: those are allowed. With `GST_VA_ALL_DRIVERS` set, any
//! driver may be loaded, so no VA encoder is. Encoders of other platforms (VideoToolbox, Media
//! Foundation, Direct3D 11, Android) are not VA and are allowed.

use crate::diagnostics;
use gst::prelude::*;
use gstreamer as gst;
use std::path::Path;

/// Kernel drivers under which a VA encoder can't be radeonsi (see the module's doc).
const ALLOWED_VA_KERNEL_DRIVERS: [&str; 2] = ["i915", "xe"];

/// Whether automatic selection may use the encoder `factory` on this host. Asks a VA encoder for
/// its device (made ready: its VA display opens, no encoding context); asks others nothing.
pub(crate) fn allows(factory: &str) -> bool {
    if !is_va(factory) {
        return true;
    }
    // Not installed: selection won't find it either, and there is nothing to exclude.
    if gst::ElementFactory::find(factory).is_none() {
        return true;
    }
    let path = va_display(factory).and_then(|context| render_node(&context));
    let kernel_driver = path.as_deref().and_then(kernel_driver);
    let all_drivers = std::env::var_os("GST_VA_ALL_DRIVERS").is_some();
    let allowed = va_allowed(kernel_driver.as_deref(), all_drivers);
    if !allowed {
        diagnostics::encoder_excluded(factory, path.as_deref(), kernel_driver.as_deref());
    }
    allowed
}

/// Whether a VA encoder on a node whose kernel driver is `kernel_driver` (when it could be
/// read) may be used, `all_drivers` saying whether GStreamer takes any VA driver.
fn va_allowed(kernel_driver: Option<&str>, all_drivers: bool) -> bool {
    !all_drivers && kernel_driver.is_some_and(|driver| ALLOWED_VA_KERNEL_DRIVERS.contains(&driver))
}

/// GStreamer's VA encoders (`va` and the older `vaapi` plugins) are named for it.
fn is_va(factory: &str) -> bool {
    factory.starts_with("va")
}

/// The VA display context `factory`'s encoder posts when made ready.
fn va_display(factory: &str) -> Option<gst::Context> {
    let encoder = gst::ElementFactory::make(factory).build().ok()?;
    let bus = gst::Bus::new();
    encoder.set_bus(Some(&bus));
    let ready = encoder.set_state(gst::State::Ready).is_ok();
    let context = ready
        .then(|| {
            bus.iter().find_map(|message| match message.view() {
                gst::MessageView::HaveContext(have) => Some(have.context()),
                _ => None,
            })
        })
        .flatten();
    let _ = encoder.set_state(gst::State::Null);
    encoder.set_bus(None);
    context
}

/// The render node a VA display context names (`path`; GStreamer 1.28's `gstvautils.c`).
fn render_node(context: &gst::Context) -> Option<String> {
    context.structure().get::<String>("path").ok()
}

/// The kernel driver bound to the render node at `path`, from sysfs.
fn kernel_driver(path: &str) -> Option<String> {
    let node = Path::new(path).file_name()?;
    let link = Path::new("/sys/class/drm").join(node).join("device/driver");
    driver_name(&std::fs::read_link(link).ok()?)
}

/// The driver a sysfs `driver` link points at: its last component.
fn driver_name(link: &Path) -> Option<String> {
    Some(link.file_name()?.to_str()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn va_encoders_are_allowed_only_on_intel_kernel_drivers() {
        assert!(va_allowed(Some("i915"), false));
        assert!(va_allowed(Some("xe"), false));
        // radeonsi runs under each of these; nouveau's VA isn't known safe either.
        for driver in ["amdgpu", "radeon", "virtio_gpu", "nouveau"] {
            assert!(!va_allowed(Some(driver), false), "{driver}");
        }
        assert!(!va_allowed(None, false));
    }

    #[test]
    fn with_every_va_driver_taken_no_va_encoder_is_allowed() {
        assert!(!va_allowed(Some("i915"), true));
    }

    #[test]
    fn software_and_other_platforms_encoders_are_allowed() {
        for factory in [
            "vp8enc",
            "openh264enc",
            "vtenc_h264_hw",
            "mfh264enc",
            "d3d11h264enc",
        ] {
            assert!(allows(factory), "{factory}");
        }
    }

    /// The context `vah264enc` posted on the RX 7900 XTX on 2026-12-01: its description names
    /// the GPU, not the driver, and a check on it once took radeonsi for another driver. Only the
    /// render node is read.
    #[test]
    fn a_va_display_is_known_by_its_render_node_whatever_its_description() {
        crate::init_gstreamer().unwrap();
        let posted = |description: &str| {
            let mut context = gst::Context::new("gst.va.display.handle", true);
            let fields = context.get_mut().unwrap().structure_mut();
            fields.set("description", description);
            fields.set("path", "/dev/dri/renderD128");
            context
        };
        let amd = posted("AMD Radeon RX 7900 XTX");
        let misleading = posted("Intel iHD driver for Intel(R) Gen Graphics - 24.4.0");
        assert_eq!(render_node(&amd).as_deref(), Some("/dev/dri/renderD128"));
        assert_eq!(render_node(&misleading), render_node(&amd));
        let no_node = gst::Context::new("gst.va.display.handle", true);
        assert_eq!(render_node(&no_node), None);
    }

    #[test]
    fn a_sysfs_driver_link_names_its_driver() {
        let link = Path::new("../../../../bus/pci/drivers/amdgpu");
        assert_eq!(driver_name(link).as_deref(), Some("amdgpu"));
    }

    /// Whether this host's `vah264enc` is allowed (made ready only: nothing encoded).
    #[test]
    #[ignore = "reads this host's GPU; run by hand"]
    fn this_hosts_va_encoder() {
        crate::init_gstreamer().unwrap();
        println!("vah264enc allowed: {}", allows("vah264enc"));
    }
}
