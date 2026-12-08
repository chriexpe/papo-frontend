//! Platform defaults and host-provided device elements. Focus, permissions and routing belong to the host.

#[cfg(target_os = "android")]
use gstreamer as gst;
#[cfg(target_os = "android")]
use gstreamer::prelude::*;

// All variants are intentionally represented on every target so host CI can
// test the complete policy matrix without cross-compiling each OS.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GstPlatform {
    Android,
    Linux,
    Windows,
    Macos,
    Other,
}

fn current_platform() -> GstPlatform {
    #[cfg(target_os = "android")]
    {
        return GstPlatform::Android;
    }
    #[cfg(target_os = "linux")]
    {
        return GstPlatform::Linux;
    }
    #[cfg(target_os = "windows")]
    {
        return GstPlatform::Windows;
    }
    #[cfg(target_os = "macos")]
    {
        return GstPlatform::Macos;
    }
    #[allow(unreachable_code)]
    GstPlatform::Other
}

fn audio_sink_candidates_for(platform: GstPlatform) -> &'static [&'static str] {
    match platform {
        GstPlatform::Android => &["openslessink", "autoaudiosink"],
        GstPlatform::Linux => &["autoaudiosink", "pipewiresink", "pulsesink", "alsasink"],
        GstPlatform::Windows => &["autoaudiosink", "wasapi2sink", "wasapisink"],
        GstPlatform::Macos => &["autoaudiosink", "osxaudiosink"],
        GstPlatform::Other => &["autoaudiosink"],
    }
}

fn audio_source_candidates_for(platform: GstPlatform) -> &'static [&'static str] {
    match platform {
        GstPlatform::Android => &["openslessrc"],
        GstPlatform::Linux => &["pipewiresrc", "pulsesrc", "alsasrc"],
        GstPlatform::Windows => &["wasapi2src", "wasapisrc"],
        GstPlatform::Macos => &["osxaudiosrc"],
        GstPlatform::Other => &["autoaudiosrc"],
    }
}

fn camera_source_candidates_for(platform: GstPlatform) -> &'static [&'static str] {
    match platform {
        GstPlatform::Android => &["ahcsrc"],
        GstPlatform::Linux => &["v4l2src"],
        GstPlatform::Windows => &["mfvideosrc", "ksvideosrc"],
        GstPlatform::Macos => &["avfvideosrc"],
        GstPlatform::Other => &["autovideosrc"],
    }
}

use crate::AudioDeviceId;
use gstreamer::Element;
use papo_sdk::{AudioDeviceKind, CameraFacing};

/// The host's choice of microphone or speaker, as the engine reads it before opening one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceChoice {
    /// No choice: the system default, through `microphone()` or `speaker()`.
    SystemDefault,
    /// The chosen device, present now.
    Listed {
        /// The device.
        id: AudioDeviceId,
        /// Changes each time the device is listed anew (a replug, a reconnect).
        listing: u64,
        /// Changes each time the user chooses it, the same device again included.
        ///
        /// A device that failed is tried again only under a new listing or a new selection.
        selection: u64,
    },
    /// The chosen device, absent now: the system default stands in until it is listed again.
    Missing(AudioDeviceId),
}

/// Supplies device elements on the media executor. Return a new unparented element for each call.
/// The host owns its platform resources until it returns an element, including cleanup if a
/// callback unwinds before returning. Implementations may select platform devices or provide
/// deterministic sources for media proofs.
pub trait MediaDevices: Send + Sync + 'static {
    /// Opens a microphone source on demand. `None` enables listen-only operation.
    fn microphone(&self) -> Option<Element> {
        first_available(audio_source_candidates_for(current_platform()))
    }

    /// Opens a camera source for this facing. `None` leaves audio running.
    fn camera(&self, facing: CameraFacing) -> Option<Element> {
        system_camera(facing)
    }

    /// Changes each time the host's camera choice changes, the same camera chosen again
    /// included: an open camera is reopened from [`MediaDevices::camera`] when it differs from
    /// the one it was opened under. Read when the engine reconciles the camera, and after
    /// [`papo_sdk::MediaCommand::DevicesChanged`].
    fn camera_selection(&self) -> u64 {
        0
    }

    /// Creates the single communication output for mixed audio.
    fn speaker(&self) -> Option<Element> {
        first_available(audio_sink_candidates_for(current_platform()))
    }

    /// The host's choice for `kind`, read each time the engine opens or rechecks that device.
    fn chosen(&self, _kind: AudioDeviceKind) -> DeviceChoice {
        DeviceChoice::SystemDefault
    }

    /// Opens the chosen device `id`. `None` when it can't be opened: the default stands in.
    fn open_chosen(&self, _kind: AudioDeviceKind, _id: &AudioDeviceId) -> Option<Element> {
        None
    }
}

/// The platform's own camera source, as [`MediaDevices::camera`] opens it by default; for a
/// host that overrides that method and still falls back to it.
#[must_use]
pub fn system_camera(_facing: CameraFacing) -> Option<Element> {
    first_available(camera_source_candidates_for(current_platform()))
}

pub(crate) struct DefaultDevices;
impl MediaDevices for DefaultDevices {}

fn first_available(factories: &[&str]) -> Option<Element> {
    factories
        .iter()
        .find_map(|name| crate::pipeline::element(name).ok())
}

pub(crate) fn initialize_platform() {
    #[cfg(target_os = "android")]
    demote_broken_decoders();
}

#[cfg(target_os = "android")]
fn demote_broken_decoders() {
    let registry = gst::Registry::get();
    let mut demoted = 0;
    for feature in registry.features(gst::ElementFactory::static_type()).iter() {
        let name = feature.name();
        let broken = name.starts_with("amcviddec-omx")
            || (name.starts_with("amcauddec-") && name.contains("opus"));
        if broken && feature.rank() > gst::Rank::MARGINAL {
            feature.set_rank(gst::Rank::NONE);
            demoted += 1;
        }
    }
    if demoted > 0 {
        log::debug!("Demoted {demoted} incompatible Android decoders");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_has_native_candidates() {
        let sinks = audio_sink_candidates_for(GstPlatform::Linux);
        assert!(sinks.contains(&"pipewiresink"));
        assert!(sinks.contains(&"pulsesink"));
        assert!(sinks.contains(&"alsasink"));
    }

    #[test]
    fn windows_uses_wasapi_not_linux_sinks() {
        let sinks = audio_sink_candidates_for(GstPlatform::Windows);
        assert!(sinks.contains(&"wasapi2sink"));
        assert!(sinks.contains(&"wasapisink"));
        assert!(!sinks.contains(&"pipewiresink"));
        assert!(!sinks.contains(&"pulsesink"));

        assert_eq!(
            audio_source_candidates_for(GstPlatform::Windows),
            &["wasapi2src", "wasapisrc"]
        );
        assert_eq!(
            camera_source_candidates_for(GstPlatform::Windows),
            &["mfvideosrc", "ksvideosrc"]
        );
    }

    #[test]
    fn macos_uses_osx_audio_not_linux_sinks() {
        let sinks = audio_sink_candidates_for(GstPlatform::Macos);
        assert!(sinks.contains(&"osxaudiosink"));
        assert!(!sinks.contains(&"pipewiresink"));
        assert!(!sinks.contains(&"alsasink"));
    }

    #[test]
    fn android_preserves_tested_fallback() {
        assert_eq!(
            audio_sink_candidates_for(GstPlatform::Android),
            &["openslessink", "autoaudiosink"]
        );
    }
}
