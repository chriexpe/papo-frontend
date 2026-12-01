//! Cameras behind a PipeWire remote the host opened for them (the Camera portal's
//! `OpenPipeWireRemote`, which shows only cameras): listing them and opening one for a call or a
//! test. Listing reads metadata only; nothing captures until an opened element plays.
//!
//! The remote stays the host's: every listing and every element connects through a duplicate of
//! it (`pipewiresrc` and PipeWire's device provider dup the `fd` they are given; checked on
//! PipeWire 1.6), so the host keeps one remote for the app's life. Asking for access, and when,
//! is the host's; which camera is chosen too. Listing waits for PipeWire's answer, so a host
//! lists off its interface thread.

use gst::prelude::*;
use gstreamer as gst;
use std::os::fd::{AsRawFd, BorrowedFd};

/// A camera's stable identity on PipeWire: its node name, the same across replugs and restarts,
/// so a host may store it as the user's choice.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CameraDeviceId(String);

impl CameraDeviceId {
    /// Restores an id a host stored earlier.
    #[must_use]
    pub fn from_stored(stored: String) -> Self {
        Self(stored)
    }

    /// The id as text, for the host to store.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A camera behind the remote now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraDevice {
    /// Stable identity, for choosing it.
    pub id: CameraDeviceId,
    /// The name the system gives it, to show as is.
    pub name: String,
}

/// The cameras behind `remote` now, in the system's order. Empty when there are none, or when
/// GStreamer or its PipeWire plugin can't list them (the system default then stands in).
#[must_use]
pub fn list_cameras(remote: BorrowedFd<'_>) -> Vec<CameraDevice> {
    if crate::init_gstreamer().is_err() {
        return Vec::new();
    }
    let Some(provider) = gst::DeviceProviderFactory::by_name("pipewiredeviceprovider") else {
        return Vec::new();
    };
    provider.set_property("fd", remote.as_raw_fd());
    if provider.start().is_err() {
        return Vec::new();
    }
    let cameras = provider
        .devices()
        .iter()
        .filter(|device| device.has_classes("Video/Source"))
        .filter_map(|device| {
            let node = device.properties()?.get::<String>("node.name").ok()?;
            Some(CameraDevice {
                id: CameraDeviceId(node),
                name: device.display_name().to_string(),
            })
        })
        .collect();
    provider.stop();
    cameras
}

/// A source for camera `id` behind `remote`, or for the remote's default camera; `None` when
/// GStreamer has no PipeWire source. Opening it is the caller's: a camera that isn't there fails
/// when it starts.
#[must_use]
pub fn open_camera(remote: BorrowedFd<'_>, id: Option<&CameraDeviceId>) -> Option<gst::Element> {
    crate::init_gstreamer().ok()?;
    let source = crate::pipeline::element("pipewiresrc").ok()?;
    source.set_property("fd", remote.as_raw_fd());
    if let Some(id) = id {
        // Older PipeWire (0.3.x) has no `target-object`: the default camera stands in.
        if source.has_property("target-object") {
            source.set_property("target-object", id.as_str());
        }
    }
    Some(source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::{fd::AsFd, unix::net::UnixStream};

    /// A remote that isn't PipeWire: nothing connects through it until a source plays.
    fn silent_remote() -> UnixStream {
        UnixStream::pair().expect("a socket pair").0
    }

    #[test]
    fn a_chosen_camera_is_asked_for_by_its_node_name() {
        let remote = silent_remote();
        let Some(source) = open_camera(
            remote.as_fd(),
            Some(&CameraDeviceId::from_stored("v4l2_input.usb-cam".into())),
        ) else {
            eprintln!("not run: no pipewiresrc in this GStreamer");
            return;
        };
        assert_eq!(source.property::<i32>("fd"), remote.as_raw_fd());
        if source.has_property("target-object") {
            assert_eq!(
                source
                    .property::<Option<String>>("target-object")
                    .as_deref(),
                Some("v4l2_input.usb-cam")
            );
        }
    }
}
