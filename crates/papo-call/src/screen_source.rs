//! The screen a host shares, as this engine takes it: a PipeWire stream the system's screen-cast
//! service opened after the person chose a screen or window (the desktop's ScreenCast portal), or
//! a synthetic picture for development and tests. The engine only captures what it is given:
//! choosing the screen, and the permission to capture it, are the host's and the system's.
//!
//! The host's release (closing its capture session) runs when the last holder lets go: the SDK
//! and the engine each hold the source while they use it (`papo_sdk::ScreenSource`).

use crate::{
    SyntheticCamera,
    pipeline::{MediaResult, element},
    synthetic_camera_with,
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{MediaFatalError, ScreenSource};
use std::{
    any::Any,
    os::fd::{AsRawFd, OwnedFd},
    sync::Mutex,
};

/// How long a still screen goes without a frame before PipeWire's last one is sent again: a
/// screen that doesn't change sends nothing new, and a receiver that joins or asks for a
/// keyframe then still gets a picture within this.
const KEEPALIVE_MS: i32 = 1_000;

/// A screen shared with the call. Dropping the last hold releases it.
pub struct HostScreen {
    stream: Stream,
    release: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

enum Stream {
    PipeWire {
        /// The connection to the PipeWire remote the portal opened for this session only.
        remote: OwnedFd,
        node_id: u32,
    },
    Synthetic(SyntheticCamera),
    #[cfg(test)]
    Element(Mutex<Option<gst::Element>>),
}

impl HostScreen {
    /// The PipeWire stream `node_id` on `remote` (the portal's `OpenPipeWireRemote`); `release`
    /// closes the host's session once nobody holds the screen. `release` must not block: it can
    /// run under the SDK's lock or on the engine's thread.
    #[must_use]
    pub fn pipewire(
        remote: OwnedFd,
        node_id: u32,
        release: impl FnOnce() + Send + 'static,
    ) -> Self {
        Self {
            stream: Stream::PipeWire { remote, node_id },
            release: Mutex::new(Some(Box::new(release))),
        }
    }

    /// A synthetic screen showing `look`, for development and tests: never a stand-in for a real
    /// one. `release` runs once nobody holds it.
    #[must_use]
    pub fn synthetic(look: SyntheticCamera, release: impl FnOnce() + Send + 'static) -> Self {
        Self {
            stream: Stream::Synthetic(look),
            release: Mutex::new(Some(Box::new(release))),
        }
    }

    /// A screen backed by a test-supplied GStreamer source element. `release` runs once nobody
    /// holds it.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn from_element(
        element: gst::Element,
        release: impl FnOnce() + Send + 'static,
    ) -> Self {
        Self {
            stream: Stream::Element(Mutex::new(Some(element))),
            release: Mutex::new(Some(Box::new(release))),
        }
    }

    /// A new source element for the stream. Each holds the remote open only while it runs: the
    /// element connects to a copy of it.
    pub(crate) fn element(&self) -> MediaResult<gst::Element> {
        match &self.stream {
            Stream::PipeWire { remote, node_id } => {
                let element = element("pipewiresrc")?;
                // The portal gives the stream's node id, which `path` takes (`target-object`
                // takes a name or serial, PipeWire 1.x). Set only what this plugin has: an older
                // one lacks the keepalive.
                let set = |name: &str, value: &dyn ToValue| {
                    let known = element.find_property(name).is_some();
                    if known {
                        element.set_property_from_value(name, &value.to_value());
                    }
                    known
                };
                if !set("fd", &remote.as_raw_fd()) {
                    return Err(MediaFatalError::DeviceError);
                }
                if !set("path", &node_id.to_string()) && !set("target-object", &node_id.to_string())
                {
                    return Err(MediaFatalError::DeviceError);
                }
                set("keepalive-time", &KEEPALIVE_MS);
                Ok(element)
            }
            Stream::Synthetic(look) => {
                let element = synthetic_camera_with(*look).ok_or(MediaFatalError::DeviceError)?;
                // Beside a synthetic camera in the same graph, whose name it would take.
                element.set_property("name", "papo-synthetic-screen");
                Ok(element)
            }
            #[cfg(test)]
            Stream::Element(element) => element
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
                .ok_or(MediaFatalError::DeviceError),
        }
    }
}

impl ScreenSource for HostScreen {
    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }
}

impl Drop for HostScreen {
    fn drop(&mut self) {
        let release = self
            .release
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(release) = release {
            release();
        }
    }
}
