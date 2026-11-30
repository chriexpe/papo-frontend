//! The user's microphone and speaker choice over a [`DeviceCatalog`], as the call engine's
//! device port. The host stores the choice and restores it; the engine reads it whenever it
//! opens or rechecks a device.

use crate::{
    AudioDeviceId, DeviceCatalog, MediaDevices,
    platform::{DefaultDevices, DeviceChoice},
};
use gstreamer::Element;
use papo_sdk::{AudioDeviceKind, CameraFacing};
use std::sync::{Arc, Mutex, PoisonError};

/// Chosen devices over the host's catalog; the system default stands in for no choice or a
/// missing one, and supplies the camera. Give it to `GstreamerMediaFactory`; after
/// [`SelectedDevices::choose`] or a catalog change, tell the running call with
/// `CallHandle::devices_changed`.
pub struct SelectedDevices {
    catalog: DeviceCatalog,
    defaults: Arc<dyn MediaDevices>,
    chosen: Mutex<Chosen>,
}

#[derive(Default)]
struct Chosen {
    microphone: Selection,
    speaker: Selection,
}

/// One kind's choice, and how many times the user has made it.
#[derive(Default)]
struct Selection {
    device: Option<AudioDeviceId>,
    count: u64,
}

impl Chosen {
    fn of(&mut self, kind: AudioDeviceKind) -> &mut Selection {
        match kind {
            AudioDeviceKind::Microphone => &mut self.microphone,
            AudioDeviceKind::Speaker => &mut self.speaker,
        }
    }
}

impl SelectedDevices {
    /// Starts with no choice: both follow the system default.
    #[must_use]
    pub fn new(catalog: DeviceCatalog) -> Self {
        Self::with_defaults(catalog, Arc::new(DefaultDevices))
    }

    /// As [`SelectedDevices::new`], with `defaults` standing for the system's default devices
    /// and camera (a media proof, or a host that opens its own).
    #[must_use]
    pub fn with_defaults(catalog: DeviceCatalog, defaults: Arc<dyn MediaDevices>) -> Self {
        Self {
            catalog,
            defaults,
            chosen: Mutex::default(),
        }
    }

    /// The devices to choose from.
    #[must_use]
    pub fn catalog(&self) -> &DeviceCatalog {
        &self.catalog
    }

    /// Chooses the device for `kind`; `None` follows the system default. A device that is absent
    /// now stays chosen and is used once it is listed. Choosing a device that failed again makes
    /// it eligible again.
    pub fn choose(&self, kind: AudioDeviceKind, device: Option<AudioDeviceId>) {
        let mut chosen = self.lock();
        let selection = chosen.of(kind);
        selection.device = device;
        selection.count += 1;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Chosen> {
        self.chosen.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl MediaDevices for SelectedDevices {
    fn microphone(&self) -> Option<Element> {
        self.defaults.microphone()
    }

    fn camera(&self, facing: CameraFacing) -> Option<Element> {
        self.defaults.camera(facing)
    }

    fn speaker(&self) -> Option<Element> {
        self.defaults.speaker()
    }

    fn chosen(&self, kind: AudioDeviceKind) -> DeviceChoice {
        let (device, selection) = {
            let mut chosen = self.lock();
            let current = chosen.of(kind);
            (current.device.clone(), current.count)
        };
        let Some(id) = device else {
            return DeviceChoice::SystemDefault;
        };
        match self.catalog.listing(kind, &id) {
            Some(listing) => DeviceChoice::Listed {
                id,
                listing,
                selection,
            },
            None => DeviceChoice::Missing(id),
        }
    }

    fn open_chosen(&self, kind: AudioDeviceKind, id: &AudioDeviceId) -> Option<Element> {
        self.catalog.open(kind, id)
    }
}
