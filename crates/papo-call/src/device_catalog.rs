//! The host's microphones and speakers, kept current from a GStreamer `DeviceMonitor`, and the
//! elements that open one of them by its stable id. Which device is chosen belongs to
//! `device_choice.rs`; when a call reopens a device belongs to the engine.
//!
//! Listing never opens a device: the monitor reads metadata only, so the microphone stays closed
//! (measured on PipeWire: no stream exists while the catalog runs).

use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::AudioDeviceKind;
use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::watch;

/// A device's stable identity: the same device keeps it across replugs and restarts, so a host
/// may store it as the user's choice. On PipeWire it is the node name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AudioDeviceId(String);

impl AudioDeviceId {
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

/// A microphone or speaker the host has now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    /// Stable identity, for choosing it.
    pub id: AudioDeviceId,
    /// The name the system gives it, to show as is.
    pub name: String,
    /// Microphone or speaker.
    pub kind: AudioDeviceKind,
}

/// The device monitor could not start (GStreamer unavailable, or no device provider ran).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceCatalogUnavailable;

impl fmt::Display for DeviceCatalogUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the audio device list could not be read")
    }
}

impl std::error::Error for DeviceCatalogUnavailable {}

#[derive(Clone)]
struct Entry {
    device: AudioDevice,
    handle: gst::Device,
    /// Stamped when listed; a device listed anew gets a new one.
    listing: u64,
}

/// Listing stamps, unique in the process.
static LISTINGS: AtomicU64 = AtomicU64::new(1);

fn next_listing() -> u64 {
    LISTINGS.fetch_add(1, Ordering::Relaxed)
}

/// The current microphones and speakers. Lives as long as the host wants device updates; dropping
/// it stops the monitor.
pub struct DeviceCatalog {
    monitor: gst::DeviceMonitor,
    entries: Arc<watch::Sender<Arc<[Entry]>>>,
}

impl DeviceCatalog {
    /// Starts watching the host's audio devices. Blocks while providers list them, so call it off
    /// the UI thread.
    ///
    /// # Errors
    /// [`DeviceCatalogUnavailable`] when GStreamer or every device provider is unusable.
    pub fn start() -> Result<Self, DeviceCatalogUnavailable> {
        crate::init_gstreamer().map_err(|_| DeviceCatalogUnavailable)?;
        let monitor = gst::DeviceMonitor::new();
        monitor.add_filter(Some("Audio/Source"), None);
        monitor.add_filter(Some("Audio/Sink"), None);
        let (entries, _) = watch::channel(Arc::<[Entry]>::from([]));
        let entries = Arc::new(entries);
        // The bus handler runs before `start` lists anything, so no change between the two is
        // lost; a device seen twice is kept once.
        let updates = Arc::clone(&entries);
        monitor.bus().set_sync_handler(move |_, message| {
            match message.view() {
                gst::MessageView::DeviceAdded(added) => add(&updates, &added.device()),
                gst::MessageView::DeviceRemoved(removed) => remove(&updates, &removed.device()),
                gst::MessageView::DeviceChanged(changed) => {
                    let (now, before) = changed.device_changed();
                    replace(&updates, &before, &now);
                }
                _ => {}
            }
            gst::BusSyncReply::Drop
        });
        if monitor.start().is_err() {
            monitor.bus().unset_sync_handler();
            return Err(DeviceCatalogUnavailable);
        }
        for device in monitor.devices() {
            add(&entries, &device);
        }
        Ok(Self { monitor, entries })
    }

    /// The devices of `kind` present now, in the order they appeared.
    #[must_use]
    pub fn devices(&self, kind: AudioDeviceKind) -> Vec<AudioDevice> {
        self.entries
            .borrow()
            .iter()
            .filter(|entry| entry.device.kind == kind)
            .map(|entry| entry.device.clone())
            .collect()
    }

    /// Wakes on every later change to the list. A host passes each change to a running call
    /// with `CallHandle::devices_changed`, so a call can return to a device that came back.
    #[must_use]
    pub fn changes(&self) -> DeviceChanges {
        DeviceChanges(self.entries.subscribe())
    }

    /// The stamp of the device `id` as listed now, or `None` when it is absent.
    pub(crate) fn listing(&self, kind: AudioDeviceKind, id: &AudioDeviceId) -> Option<u64> {
        self.entries
            .borrow()
            .iter()
            .find(|entry| entry.device.kind == kind && entry.device.id == *id)
            .map(|entry| entry.listing)
    }

    /// Creates an element for the listed device `id`, or `None` if it is gone or can't be opened.
    pub(crate) fn open(&self, kind: AudioDeviceKind, id: &AudioDeviceId) -> Option<gst::Element> {
        // Element creation happens outside the list's lock.
        let handle = self.find(kind, id)?;
        // Only PipeWire's own devices are opened by node name; through the PulseAudio socket
        // alone (a sandbox), the provider's element addresses the device by its stable name.
        match pipewire_node(&handle).filter(|_| from_pipewire(&handle)) {
            Some(node) => open_pipewire_node(kind, &node),
            None => handle.create_element(None).ok(),
        }
    }

    fn find(&self, kind: AudioDeviceKind, id: &AudioDeviceId) -> Option<gst::Device> {
        self.entries
            .borrow()
            .iter()
            .find(|entry| entry.device.kind == kind && entry.device.id == *id)
            .map(|entry| entry.handle.clone())
    }
}

/// Changes to a [`DeviceCatalog`]'s list, for one listener.
pub struct DeviceChanges(watch::Receiver<Arc<[Entry]>>);

impl DeviceChanges {
    /// Waits for the next change. Changes made while nobody waited count as one. `false` once the
    /// catalog is gone.
    pub async fn changed(&mut self) -> bool {
        self.0.changed().await.is_ok()
    }
}

impl Drop for DeviceCatalog {
    fn drop(&mut self) {
        self.monitor.stop();
        self.monitor.bus().unset_sync_handler();
    }
}

fn add(entries: &watch::Sender<Arc<[Entry]>>, handle: &gst::Device) {
    let Some(device) = describe(handle) else {
        return;
    };
    entries.send_if_modified(|list| {
        if list.iter().any(|entry| entry.handle == *handle) {
            return false;
        }
        let mut next = list.to_vec();
        next.push(Entry {
            device,
            handle: handle.clone(),
            listing: next_listing(),
        });
        *list = next.into();
        true
    });
}

fn remove(entries: &watch::Sender<Arc<[Entry]>>, handle: &gst::Device) {
    entries.send_if_modified(|list| {
        if !list.iter().any(|entry| entry.handle == *handle) {
            return false;
        }
        *list = list
            .iter()
            .filter(|entry| entry.handle != *handle)
            .cloned()
            .collect();
        true
    });
}

/// Replaces a device in place, in one update: a reader never sees it missing.
fn replace(entries: &watch::Sender<Arc<[Entry]>>, before: &gst::Device, now: &gst::Device) {
    let Some(device) = describe(now) else {
        remove(entries, before);
        return;
    };
    entries.send_if_modified(|list| {
        let Some(index) = list.iter().position(|entry| entry.handle == *before) else {
            return false;
        };
        let mut next = list.to_vec();
        next[index] = Entry {
            device,
            handle: now.clone(),
            listing: next_listing(),
        };
        *list = next.into();
        true
    });
}

fn describe(handle: &gst::Device) -> Option<AudioDevice> {
    let kind = kind_of(&handle.device_class())?;
    if handle.properties().is_some_and(|props| is_monitor(&props)) {
        return None;
    }
    let name = handle.display_name().to_string();
    // Without a PipeWire node the provider gives no stable id; its name is the best there is.
    let id = pipewire_node(handle).unwrap_or_else(|| name.clone());
    Some(AudioDevice {
        id: AudioDeviceId(id),
        name,
        kind,
    })
}

/// Classifies by the device class alone: PipeWire's provider proposes a sink element for a virtual
/// source, so its element choice is never trusted for direction.
fn kind_of(class: &str) -> Option<AudioDeviceKind> {
    let mut parts = class.split('/');
    match (parts.next(), parts.next()) {
        (Some("Audio"), Some("Source")) => Some(AudioDeviceKind::Microphone),
        (Some("Audio"), Some("Sink")) => Some(AudioDeviceKind::Speaker),
        _ => None,
    }
}

/// A sink's monitor: the PulseAudio provider lists it as a source, under the sink's node name. It
/// is not a microphone.
fn is_monitor(props: &gst::StructureRef) -> bool {
    props
        .get::<&str>("device.class")
        .is_ok_and(|class| class == "monitor")
}

fn from_pipewire(handle: &gst::Device) -> bool {
    handle.type_().name() == "GstPipeWireDevice"
}

fn pipewire_node(handle: &gst::Device) -> Option<String> {
    handle
        .properties()?
        .get::<String>("node.name")
        .ok()
        .filter(|name| !name.is_empty())
}

/// Opens a PipeWire node by its stable name; the provider's own elements target a per-session
/// serial instead.
///
/// - Microphone: `pipewiresrc` that never moves to another node. When its node goes, the element
///   fails at once ("target not found", measured) instead of PipeWire moving the stream onto the
///   default microphone, so the engine decides and reports the fallback.
/// - Speaker: `pulsesink`, as the default output already is. `pipewiresink` hangs in teardown
///   after its node goes (measured). PipeWire links a `pulsesink` whose node is missing or gone
///   to the default output itself, without an error.
fn open_pipewire_node(kind: AudioDeviceKind, node: &str) -> Option<gst::Element> {
    match kind {
        AudioDeviceKind::Microphone => {
            let source = crate::pipeline::element("pipewiresrc").ok()?;
            // Older PipeWire (0.3.x) has no `target-object`, and setting an unknown property
            // panics: without it the device can't be chosen, so the default stands in.
            if !source.has_property("target-object") || !source.has_property("stream-properties") {
                return None;
            }
            source.set_property("target-object", node);
            let stream = gst::Structure::builder("props")
                .field("node.dont-reconnect", true)
                .field("node.dont-fallback", true)
                .build();
            source.set_property("stream-properties", stream);
            Some(source)
        }
        AudioDeviceKind::Speaker => {
            let sink = crate::pipeline::element("pulsesink").ok()?;
            if !sink.has_property("device") {
                return None;
            }
            sink.set_property("device", node);
            Some(sink)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sink_monitor_is_not_a_microphone() {
        gst::init().unwrap();
        let monitor = gst::Structure::builder("props")
            .field("device.class", "monitor")
            .build();
        let microphone = gst::Structure::builder("props")
            .field("device.class", "sound")
            .build();
        assert!(is_monitor(&monitor));
        assert!(!is_monitor(&microphone));
        assert!(!is_monitor(&gst::Structure::new_empty("props")));
    }

    #[test]
    fn direction_comes_from_the_device_class() {
        assert_eq!(kind_of("Audio/Source"), Some(AudioDeviceKind::Microphone));
        assert_eq!(
            kind_of("Audio/Source/Virtual"),
            Some(AudioDeviceKind::Microphone)
        );
        assert_eq!(kind_of("Audio/Sink"), Some(AudioDeviceKind::Speaker));
        assert_eq!(kind_of("Video/Source"), None);
        assert_eq!(kind_of("Audio"), None);
        assert_eq!(kind_of("Sink/Audio"), None);
    }
}
