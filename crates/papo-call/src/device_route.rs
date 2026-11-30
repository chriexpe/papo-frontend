//! Which device a microphone or speaker branch should have open, given the host's choice, and
//! when and why the system default stands in for it. Building and tearing down the branch
//! belongs to `mic.rs` and `speaker.rs`.
//!
//! Invariants:
//! - A chosen device is opened while the host's catalog lists it; otherwise the default is.
//! - A chosen device that fails, or can't be opened, is skipped for as long as that listing and
//!   that selection of it last: no reopen loop, and no dropout of the working default on
//!   unrelated device changes. A replug or reconnect lists it anew, and choosing it again
//!   selects it anew, so either makes it eligible again.
//! - The default stands in as `Disconnected` for a chosen device that was in use in this call,
//!   as `Unavailable` for one that was not (absent at join, or chosen while absent).
//! - The fallback report changes only when the default starts or stops standing in, or its
//!   reason changes. Nothing open (a muted microphone) changes nothing, so unmuting onto the
//!   same fallback is not a new one.

use crate::{AudioDeviceId, MediaDevices, pipeline::MediaResult, platform::DeviceChoice};
use gstreamer as gst;
use papo_sdk::{AudioDeviceKind, FallbackReason, MediaReportKind};

/// What a branch has open.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Endpoint {
    SystemDefault,
    Chosen(AudioDeviceId),
}

/// The chosen device as listed and selected now; a failure is remembered against it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Attempt {
    id: AudioDeviceId,
    listing: u64,
    selection: u64,
}

pub(crate) struct DeviceRoute {
    kind: AudioDeviceKind,
    /// The host's choice when last read, listed or not.
    chosen: Option<AudioDeviceId>,
    /// The chosen device as listed and selected when last read; `None` while it is absent.
    attempt: Option<Attempt>,
    /// The attempt that failed; skipped while it is the current one.
    failed: Option<Attempt>,
    /// The chosen device once it has been open in this call, until another is chosen.
    used: Option<AudioDeviceId>,
    open: Option<Endpoint>,
    reported: Option<FallbackReason>,
}

impl DeviceRoute {
    pub fn new(kind: AudioDeviceKind) -> Self {
        Self {
            kind,
            chosen: None,
            attempt: None,
            failed: None,
            used: None,
            open: None,
            reported: None,
        }
    }

    /// Whether the open branch is not where the host's choice says it should be. Reads the
    /// choice, so the next fallback report reflects it.
    pub fn needs_reopen(&mut self, devices: &dyn MediaDevices) -> bool {
        let target = self.target(devices);
        self.open.as_ref() != Some(&target)
    }

    /// Opens what the choice says, through `attach`. A chosen device that can't be created or
    /// attached is marked failed and the default is tried in the same call. `None` when nothing
    /// could be opened.
    pub fn open<T>(
        &mut self,
        devices: &dyn MediaDevices,
        mut attach: impl FnMut(gst::Element) -> MediaResult<T>,
    ) -> Option<T> {
        if let Endpoint::Chosen(id) = self.target(devices) {
            let opened = devices
                .open_chosen(self.kind, &id)
                .and_then(|element| attach(element).ok());
            if opened.is_some() {
                self.used = Some(id.clone());
                self.open = Some(Endpoint::Chosen(id));
                return opened;
            }
            self.failed.clone_from(&self.attempt);
        }
        let default = match self.kind {
            AudioDeviceKind::Microphone => devices.microphone(),
            AudioDeviceKind::Speaker => devices.speaker(),
        };
        let opened = default.and_then(|element| attach(element).ok());
        self.open = opened.as_ref().map(|_| Endpoint::SystemDefault);
        opened
    }

    pub fn closed(&mut self) {
        self.open = None;
    }

    /// The open device failed while running. `true` when it was the chosen one, so the default
    /// can take over; the default failing leaves nothing to fall back to.
    pub fn failed(&mut self) -> bool {
        match self.open.take() {
            Some(Endpoint::Chosen(_)) => {
                self.failed.clone_from(&self.attempt);
                true
            }
            _ => false,
        }
    }

    /// The report to send if the default started or stopped standing in, or its reason changed,
    /// since the last one.
    pub fn fallback_change(&mut self) -> Option<MediaReportKind> {
        let open = self.open.as_ref()?;
        let reason = (self.chosen.is_some() && *open == Endpoint::SystemDefault).then(|| {
            if self.used == self.chosen {
                FallbackReason::Disconnected
            } else {
                FallbackReason::Unavailable
            }
        });
        if reason == self.reported {
            return None;
        }
        self.reported = reason;
        Some(MediaReportKind::DeviceFallback {
            device: self.kind,
            reason,
        })
    }

    fn target(&mut self, devices: &dyn MediaDevices) -> Endpoint {
        let (chosen, attempt) = match devices.chosen(self.kind) {
            DeviceChoice::SystemDefault => (None, None),
            DeviceChoice::Listed {
                id,
                listing,
                selection,
            } => {
                let attempt = Attempt {
                    id: id.clone(),
                    listing,
                    selection,
                };
                (Some(id), Some(attempt))
            }
            DeviceChoice::Missing(id) => (Some(id), None),
        };
        if self.used != chosen {
            self.used = None;
        }
        self.chosen = chosen;
        self.attempt = attempt;
        if self.failed != self.attempt {
            self.failed = None;
        }
        match &self.attempt {
            Some(attempt) if self.failed.is_none() => Endpoint::Chosen(attempt.id.clone()),
            _ => Endpoint::SystemDefault,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gst::prelude::*;
    use std::sync::Mutex;

    /// A host whose choice and catalog the test sets; elements are named after what they open.
    #[derive(Default)]
    struct Host {
        choice: Mutex<Option<DeviceChoice>>,
        broken: Mutex<bool>,
    }

    impl Host {
        fn set(&self, choice: DeviceChoice) {
            *self.choice.lock().unwrap() = Some(choice);
        }
        fn break_chosen(&self, broken: bool) {
            *self.broken.lock().unwrap() = broken;
        }
    }

    fn named(name: &str) -> gst::Element {
        gst::ElementFactory::make("fakesrc")
            .name(name)
            .build()
            .unwrap()
    }

    impl MediaDevices for Host {
        fn microphone(&self) -> Option<gst::Element> {
            Some(named("default"))
        }
        fn chosen(&self, _kind: AudioDeviceKind) -> DeviceChoice {
            self.choice
                .lock()
                .unwrap()
                .clone()
                .unwrap_or(DeviceChoice::SystemDefault)
        }
        fn open_chosen(&self, _kind: AudioDeviceKind, id: &AudioDeviceId) -> Option<gst::Element> {
            (!*self.broken.lock().unwrap()).then(|| named(id.as_str()))
        }
    }

    fn id(name: &str) -> AudioDeviceId {
        AudioDeviceId::from_stored(name.into())
    }

    /// The device `name` in its `listing`-th appearance and `selection`-th choice.
    fn listed(name: &str, listing: u64, selection: u64) -> DeviceChoice {
        DeviceChoice::Listed {
            id: id(name),
            listing,
            selection,
        }
    }

    fn open(route: &mut DeviceRoute, host: &Host) -> Option<String> {
        route.open(host, |element| Ok(element.name().to_string()))
    }

    /// What a route reports now: `None` when nothing changed, `Some(reason)` otherwise.
    fn reported(route: &mut DeviceRoute) -> Option<Option<FallbackReason>> {
        match route.fallback_change() {
            Some(MediaReportKind::DeviceFallback { reason, .. }) => Some(reason),
            _ => None,
        }
    }

    const UNCHANGED: Option<Option<FallbackReason>> = None;
    const IN_USE: Option<Option<FallbackReason>> = Some(None);
    const UNAVAILABLE: Option<Option<FallbackReason>> = Some(Some(FallbackReason::Unavailable));
    const DISCONNECTED: Option<Option<FallbackReason>> = Some(Some(FallbackReason::Disconnected));

    #[test]
    fn the_choice_is_used_while_listed_and_a_drop_is_a_disconnection() {
        gst::init().unwrap();
        let host = Host::default();
        let mut route = DeviceRoute::new(AudioDeviceKind::Microphone);
        assert_eq!(open(&mut route, &host).as_deref(), Some("default"));
        assert_eq!(reported(&mut route), UNCHANGED);

        host.set(listed("usb", 1, 1));
        assert!(route.needs_reopen(&host));
        assert_eq!(open(&mut route, &host).as_deref(), Some("usb"));
        assert!(!route.needs_reopen(&host));
        assert_eq!(reported(&mut route), UNCHANGED);

        host.set(DeviceChoice::Missing(id("usb")));
        assert!(route.needs_reopen(&host));
        assert_eq!(open(&mut route, &host).as_deref(), Some("default"));
        assert_eq!(reported(&mut route), DISCONNECTED);
        assert_eq!(reported(&mut route), UNCHANGED);

        // Back in the list: the call returns to it.
        host.set(listed("usb", 2, 1));
        assert!(route.needs_reopen(&host));
        assert_eq!(open(&mut route, &host).as_deref(), Some("usb"));
        assert_eq!(reported(&mut route), IN_USE);
    }

    #[test]
    fn a_device_absent_at_join_or_chosen_while_absent_is_unavailable() {
        gst::init().unwrap();
        let host = Host::default();
        let mut route = DeviceRoute::new(AudioDeviceKind::Microphone);
        host.set(DeviceChoice::Missing(id("usb")));
        assert_eq!(open(&mut route, &host).as_deref(), Some("default"));
        assert_eq!(reported(&mut route), UNAVAILABLE);

        host.set(listed("usb", 1, 1));
        assert!(route.needs_reopen(&host));
        assert_eq!(open(&mut route, &host).as_deref(), Some("usb"));
        assert_eq!(reported(&mut route), IN_USE);

        // Another device, chosen while it is absent, was never in use here.
        host.set(DeviceChoice::Missing(id("dock")));
        assert!(route.needs_reopen(&host));
        assert_eq!(open(&mut route, &host).as_deref(), Some("default"));
        assert_eq!(reported(&mut route), UNAVAILABLE);
    }

    #[test]
    fn a_failed_choice_is_skipped_while_that_listing_lasts() {
        gst::init().unwrap();
        let host = Host::default();
        let mut route = DeviceRoute::new(AudioDeviceKind::Microphone);
        host.set(listed("usb", 1, 1));
        assert_eq!(open(&mut route, &host).as_deref(), Some("usb"));

        // Unplugged: the element fails before the catalog notices.
        assert!(route.failed());
        assert_eq!(open(&mut route, &host).as_deref(), Some("default"));
        assert_eq!(reported(&mut route), DISCONNECTED);
        assert!(!route.needs_reopen(&host), "same listing: never retried");

        // Unlisted, then listed anew: tried again.
        host.set(DeviceChoice::Missing(id("usb")));
        assert!(!route.needs_reopen(&host));
        host.set(listed("usb", 2, 1));
        assert!(route.needs_reopen(&host), "replugged");
        assert_eq!(open(&mut route, &host).as_deref(), Some("usb"));
        assert_eq!(reported(&mut route), IN_USE);

        // Listed anew before the engine ever saw it unlisted (a quick reconnect): tried again.
        assert!(route.failed());
        assert_eq!(open(&mut route, &host).as_deref(), Some("default"));
        assert_eq!(reported(&mut route), DISCONNECTED);
        assert!(!route.needs_reopen(&host));
        host.set(listed("usb", 3, 1));
        assert!(route.needs_reopen(&host));
        assert_eq!(open(&mut route, &host).as_deref(), Some("usb"));
        assert_eq!(reported(&mut route), IN_USE);
    }

    #[test]
    fn a_failed_choice_is_eligible_again_when_chosen_again() {
        gst::init().unwrap();
        let host = Host::default();
        let mut route = DeviceRoute::new(AudioDeviceKind::Microphone);
        host.set(listed("usb", 1, 1));
        assert_eq!(open(&mut route, &host).as_deref(), Some("usb"));
        assert!(route.failed());
        assert_eq!(open(&mut route, &host).as_deref(), Some("default"));
        assert_eq!(reported(&mut route), DISCONNECTED);
        assert!(!route.needs_reopen(&host));

        host.set(listed("usb", 1, 2));
        assert!(route.needs_reopen(&host), "chosen again from the menu");
        assert_eq!(open(&mut route, &host).as_deref(), Some("usb"));
        assert_eq!(reported(&mut route), IN_USE);
    }

    #[test]
    fn a_choice_that_cannot_open_falls_back_once_and_never_drops_the_default() {
        gst::init().unwrap();
        let host = Host::default();
        let mut route = DeviceRoute::new(AudioDeviceKind::Microphone);
        host.set(listed("usb", 1, 1));
        host.break_chosen(true);
        assert_eq!(open(&mut route, &host).as_deref(), Some("default"));
        assert_eq!(reported(&mut route), UNAVAILABLE);
        // Unrelated device changes leave the working default alone.
        for _ in 0..3 {
            assert!(!route.needs_reopen(&host));
        }

        // Choosing none ends the fallback; choosing it again ends the skip.
        host.set(DeviceChoice::SystemDefault);
        assert!(!route.needs_reopen(&host));
        assert_eq!(reported(&mut route), IN_USE);
        host.set(listed("usb", 1, 1));
        assert!(route.needs_reopen(&host));
    }

    #[test]
    fn closing_keeps_the_fallback_and_the_default_failing_has_none() {
        gst::init().unwrap();
        let host = Host::default();
        let mut route = DeviceRoute::new(AudioDeviceKind::Microphone);
        host.set(DeviceChoice::Missing(id("usb")));
        assert_eq!(open(&mut route, &host).as_deref(), Some("default"));
        assert_eq!(reported(&mut route), UNAVAILABLE);
        // Muted and unmuted onto the same fallback: nothing new to report.
        route.closed();
        assert_eq!(reported(&mut route), UNCHANGED);
        assert_eq!(open(&mut route, &host).as_deref(), Some("default"));
        assert_eq!(reported(&mut route), UNCHANGED);
        assert!(!route.failed(), "the default has nothing to fall back to");
        assert!(route.needs_reopen(&host));
    }
}
