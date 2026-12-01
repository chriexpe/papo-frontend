//! The microphone and speaker calls use (`docs/design.md` §17.6, §17.9): the person's choice
//! over `papo-call`'s device catalog, as the call engine's device port.
//!
//! The catalog starts only when something needs it, never at launch: listing devices initialises
//! GStreamer and keeps a `PipeWire` monitor running. It starts off the UI thread when a Join is
//! pressed, the Voice and video page opens or a devices menu opens (the shell's), or, on the
//! media executor, when a call opens a chosen device before then. Until it runs, the choice read
//! from the settings file waits here; a call never hears that a chosen device is missing while
//! the catalog is still starting, which would raise a fallback that isn't one. A catalog that
//! can't start leaves every call on the system's devices.
//!
//! Owns the choice handed to the engine and the catalog's start; what was chosen, and its name,
//! is `voice_settings`'; telling a running call is the shell's, through the fenced control path.
//! The camera comes from `camera_source`, held here so the engine reaches it as a device.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use gstreamer::Element;
use papo_call::{
    AudioDeviceId, DeviceCatalog, DeviceChanges, DeviceChoice, MediaDevices, SelectedDevices,
};
use papo_sdk::AudioDeviceKind;

use crate::camera_source::CameraSource;

/// A microphone or speaker as the menus list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Device {
    /// Its stable id, as saved.
    pub(crate) id: String,
    /// The name the system gives it.
    pub(crate) name: String,
}

/// The devices present now, by kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DeviceLists {
    pub(crate) microphones: Vec<Device>,
    pub(crate) speakers: Vec<Device>,
}

impl DeviceLists {
    /// The devices of `kind`.
    pub(crate) fn of(&self, kind: AudioDeviceKind) -> &[Device] {
        match kind {
            AudioDeviceKind::Microphone => &self.microphones,
            AudioDeviceKind::Speaker => &self.speakers,
        }
    }
}

/// The choice and, once started, the catalog it is made over; and the camera's source.
pub(crate) struct CallDevices {
    state: Mutex<State>,
    /// Held by the one start that runs; a second waits for it.
    starting: Mutex<()>,
    camera: CameraSource,
}

enum State {
    /// The choice read from the settings file, or made since, waiting for the catalog.
    NotStarted {
        microphone: Option<AudioDeviceId>,
        speaker: Option<AudioDeviceId>,
    },
    Started(Arc<SelectedDevices>),
    /// The catalog could not start: calls use the system's devices.
    Unavailable,
}

impl CallDevices {
    /// The choice saved on this device (stable ids; none for the system default).
    pub(crate) fn new(
        microphone: Option<String>,
        speaker: Option<String>,
        camera: Option<String>,
    ) -> CallDevices {
        CallDevices {
            state: Mutex::new(State::NotStarted {
                microphone: microphone.map(AudioDeviceId::from_stored),
                speaker: speaker.map(AudioDeviceId::from_stored),
            }),
            starting: Mutex::new(()),
            camera: CameraSource::new(camera),
        }
    }

    /// Devices for tests: the system's, with `camera` as the camera's source.
    #[cfg(test)]
    pub(crate) fn with_camera(camera: CameraSource) -> CallDevices {
        CallDevices {
            state: Mutex::new(State::Unavailable),
            starting: Mutex::new(()),
            camera,
        }
    }

    /// Where the camera comes from, and whether it may be opened.
    pub(crate) fn camera(&self) -> &CameraSource {
        &self.camera
    }

    /// Starts the catalog unless it runs or could not start; blocks while the system lists its
    /// devices, so never on the UI thread. The selection, or none when there is no catalog.
    pub(crate) fn start(&self) -> Option<Arc<SelectedDevices>> {
        match &*self.lock() {
            State::Started(selected) => return Some(Arc::clone(selected)),
            State::Unavailable => return None,
            State::NotStarted { .. } => {}
        }
        let _one = self.starting.lock().unwrap_or_else(PoisonError::into_inner);
        // Another start may have finished while this one waited.
        match &*self.lock() {
            State::Started(selected) => return Some(Arc::clone(selected)),
            State::Unavailable => return None,
            State::NotStarted { .. } => {}
        }
        let started = DeviceCatalog::start();
        let mut state = self.lock();
        match started {
            Ok(catalog) => {
                let selected = Arc::new(SelectedDevices::new(catalog));
                // The choice as it is now: one made while the catalog started is not lost.
                if let State::NotStarted {
                    microphone,
                    speaker,
                } = &*state
                {
                    selected.choose(AudioDeviceKind::Microphone, microphone.clone());
                    selected.choose(AudioDeviceKind::Speaker, speaker.clone());
                }
                *state = State::Started(Arc::clone(&selected));
                Some(selected)
            }
            Err(error) => {
                log::warn!("calls use the system's devices: {error}");
                *state = State::Unavailable;
                None
            }
        }
    }

    /// Chooses `id` for `kind`; none follows the system default. A running call hears of it
    /// from the shell.
    pub(crate) fn choose(&self, kind: AudioDeviceKind, id: Option<String>) {
        let id = id.map(AudioDeviceId::from_stored);
        match &mut *self.lock() {
            State::NotStarted {
                microphone,
                speaker,
            } => match kind {
                AudioDeviceKind::Microphone => *microphone = id,
                AudioDeviceKind::Speaker => *speaker = id,
            },
            State::Started(selected) => selected.choose(kind, id),
            State::Unavailable => {}
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn started(&self) -> Option<Arc<SelectedDevices>> {
        match &*self.lock() {
            State::Started(selected) => Some(Arc::clone(selected)),
            State::NotStarted { .. } | State::Unavailable => None,
        }
    }
}

/// The devices `selected`'s catalog lists now.
pub(crate) fn listed(selected: &SelectedDevices) -> DeviceLists {
    let of = |kind| {
        selected
            .catalog()
            .devices(kind)
            .into_iter()
            .map(|device| Device {
                id: device.id.as_str().to_owned(),
                name: device.name,
            })
            .collect()
    };
    DeviceLists {
        microphones: of(AudioDeviceKind::Microphone),
        speakers: of(AudioDeviceKind::Speaker),
    }
}

/// Wakes on each later change to `selected`'s list.
pub(crate) fn changes(selected: &SelectedDevices) -> DeviceChanges {
    selected.catalog().changes()
}

impl MediaDevices for CallDevices {
    // The system's microphone and speaker are the trait's own defaults.

    fn camera(&self, _facing: papo_sdk::CameraFacing) -> Option<Element> {
        self.camera.open()
    }

    fn camera_selection(&self) -> u64 {
        self.camera.selection()
    }

    fn chosen(&self, kind: AudioDeviceKind) -> DeviceChoice {
        let waiting = match &*self.lock() {
            State::Started(selected) => return selected.chosen(kind),
            State::Unavailable => return DeviceChoice::SystemDefault,
            State::NotStarted {
                microphone,
                speaker,
            } => match kind {
                AudioDeviceKind::Microphone => microphone.is_some(),
                AudioDeviceKind::Speaker => speaker.is_some(),
            },
        };
        if !waiting {
            return DeviceChoice::SystemDefault;
        }
        // A device was chosen: whether it is there is the catalog's to say, so it starts now,
        // on the media executor.
        match self.start() {
            Some(selected) => selected.chosen(kind),
            None => DeviceChoice::SystemDefault,
        }
    }

    fn open_chosen(&self, kind: AudioDeviceKind, id: &AudioDeviceId) -> Option<Element> {
        self.started()?.open_chosen(kind, id)
    }
}
