//! The host supplies new unparented device elements and reads its current selection. A failed
//! callback has transferred no element. End the attempt and let the engine release the graph
//! it already owns, without unwinding through an in-progress graph mutation.

use crate::{AudioDeviceId, DeviceChoice, MediaDevices, attempt_workers::AttemptWorkers};
use gstreamer::Element;
use papo_sdk::{AudioDeviceKind, CameraFacing, MediaFatalError};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

pub(crate) struct AttemptDevices {
    host: Arc<dyn MediaDevices>,
    workers: AttemptWorkers,
}

impl AttemptDevices {
    pub(crate) fn new(host: Arc<dyn MediaDevices>, workers: AttemptWorkers) -> Self {
        Self { host, workers }
    }

    fn read<T>(&self, fallback: T, f: impl FnOnce(&dyn MediaDevices) -> T) -> T {
        if self.workers.stopping() {
            return fallback;
        }
        match catch_unwind(AssertUnwindSafe(|| f(self.host.as_ref()))) {
            Ok(value) => value,
            Err(_) => {
                self.workers.fail(MediaFatalError::Internal);
                fallback
            }
        }
    }
}

impl MediaDevices for AttemptDevices {
    fn microphone(&self) -> Option<Element> {
        self.read(None, |host| host.microphone())
    }

    fn speaker(&self) -> Option<Element> {
        self.read(None, |host| host.speaker())
    }

    fn camera(&self, facing: CameraFacing) -> Option<Element> {
        self.read(None, |host| host.camera(facing))
    }

    fn camera_selection(&self) -> u64 {
        self.read(0, |host| host.camera_selection())
    }

    fn chosen(&self, kind: AudioDeviceKind) -> DeviceChoice {
        self.read(DeviceChoice::SystemDefault, |host| host.chosen(kind))
    }

    fn open_chosen(&self, kind: AudioDeviceKind, id: &AudioDeviceId) -> Option<Element> {
        self.read(None, |host| host.open_chosen(kind, id))
    }
}
