//! Device choice through a running lease, without devices: synthetic elements stand for the
//! host's microphones and speakers, and the test plays the host that changes the choice.

use gst::prelude::*;
use gstreamer as gst;
use papo_call::{AudioDeviceId, DeviceChoice, GstreamerMediaFactory, MediaDevices, ReceiveSlots};
use papo_sdk::{
    AudioDeviceKind, CallAttemptId, CaptureState, FallbackReason, InitialMediaSettings,
    MediaCommand, MediaEngineFactory, MediaLease, MediaReportKind, MediaReportSink,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc;

/// Elements named after the device they stand for, with every one handed out remembered.
#[derive(Default)]
struct Host {
    choice: Mutex<HashMap<AudioDeviceKind, DeviceChoice>>,
    opened: Mutex<Vec<(String, gst::glib::WeakRef<gst::Element>)>>,
    /// Chosen devices that are listed but can't be opened.
    unopenable: Mutex<Vec<String>>,
}

impl Host {
    fn choose(&self, kind: AudioDeviceKind, choice: DeviceChoice) {
        self.choice.lock().unwrap().insert(kind, choice);
    }

    fn opened(&self) -> Vec<String> {
        let opened = self.opened.lock().unwrap();
        opened.iter().map(|(name, _)| name.clone()).collect()
    }

    /// Names of the handed-out elements still alive.
    fn alive(&self) -> Vec<String> {
        let opened = self.opened.lock().unwrap();
        opened
            .iter()
            .filter(|(_, element)| element.upgrade().is_some())
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Waits briefly for the GStreamer bus to drop `StateChanged` message refs to retired
    /// elements after a device switch, then asserts the exact alive set.
    async fn wait_alive(&self, expected: &[&str]) {
        let expected: Vec<String> = expected.iter().map(|name| (*name).to_owned()).collect();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        loop {
            let alive = self.alive();
            if alive == expected {
                return;
            }
            if tokio::time::Instant::now() >= deadline {
                assert_eq!(alive, expected, "retired element still alive after switch");
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    fn remember(&self, name: &str, element: gst::Element) -> Option<gst::Element> {
        let mut opened = self.opened.lock().unwrap();
        opened.push((name.to_owned(), element.downgrade()));
        Some(element)
    }

    fn microphone_named(&self, name: &str) -> Option<gst::Element> {
        let tone = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property_from_str("wave", "silence")
            .build()
            .ok()?;
        self.remember(name, tone)
    }

    /// Fails the live element standing for `name` as an unplugged device does: an error on the
    /// bus, whether or not data flows.
    fn unplug(&self, name: &str) {
        let element = {
            let opened = self.opened.lock().unwrap();
            opened
                .iter()
                .rev()
                .find(|(opened, _)| opened == name)
                .and_then(|(_, element)| element.upgrade())
                .expect("the device is open")
        };
        gst::element_error!(element, gst::ResourceError::NotFound, ["unplugged"]);
    }

    fn speaker_named(&self, name: &str) -> Option<gst::Element> {
        let sink = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .ok()?;
        self.remember(name, sink)
    }
}

impl MediaDevices for Host {
    fn microphone(&self) -> Option<gst::Element> {
        self.microphone_named("default-mic")
    }

    fn speaker(&self) -> Option<gst::Element> {
        self.speaker_named("default-speaker")
    }

    fn chosen(&self, kind: AudioDeviceKind) -> DeviceChoice {
        let choice = self.choice.lock().unwrap();
        choice
            .get(&kind)
            .cloned()
            .unwrap_or(DeviceChoice::SystemDefault)
    }

    fn open_chosen(&self, kind: AudioDeviceKind, id: &AudioDeviceId) -> Option<gst::Element> {
        if self
            .unopenable
            .lock()
            .unwrap()
            .iter()
            .any(|name| name == id.as_str())
        {
            return None;
        }
        match kind {
            AudioDeviceKind::Microphone => self.microphone_named(id.as_str()),
            AudioDeviceKind::Speaker => self.speaker_named(id.as_str()),
        }
    }
}

fn id(name: &str) -> AudioDeviceId {
    AudioDeviceId::from_stored(name.into())
}

/// The device `name` in its `listing`-th appearance in the host's catalog.
fn listed(name: &str, listing: u64) -> DeviceChoice {
    chosen_again(name, listing, 1)
}

/// The device `name` in its `listing`-th appearance, chosen for the `selection`-th time.
fn chosen_again(name: &str, listing: u64, selection: u64) -> DeviceChoice {
    DeviceChoice::Listed {
        id: id(name),
        listing,
        selection,
    }
}

struct Call {
    lease: Box<dyn MediaLease>,
    reports: mpsc::Receiver<papo_sdk::MediaReport>,
}

async fn start(host: &Arc<Host>) -> Call {
    start_with(host, InitialMediaSettings::default()).await
}

async fn start_with(host: &Arc<Host>, settings: InitialMediaSettings) -> Call {
    let factory = GstreamerMediaFactory::new(host.clone(), ReceiveSlots::default());
    let (sink, reports) = MediaReportSink::channel(64);
    let lease = factory
        .start(CallAttemptId::from_raw(1), vec![], settings, sink)
        .await
        .unwrap();
    Call { lease, reports }
}

impl Call {
    /// Sends `command` and gathers reports until `done` holds for one of them.
    async fn until(
        &mut self,
        command: Option<MediaCommand>,
        done: impl Fn(&MediaReportKind) -> bool,
    ) -> Vec<MediaReportKind> {
        if let Some(command) = command {
            self.lease.send(command).unwrap();
        }
        let mut seen = Vec::new();
        tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(report) = self.reports.recv().await {
                let finished = done(&report.kind);
                seen.push(report.kind);
                if finished {
                    return;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no matching report; saw {seen:?}"));
        seen
    }

    /// Sends `command` and gathers its reports: a microphone update closes every command that
    /// touches devices or mute.
    async fn mic_state(&mut self, command: MediaCommand) -> Vec<MediaReportKind> {
        self.until(Some(command), |kind| {
            matches!(kind, MediaReportKind::MicCapture(_))
        })
        .await
    }
}

/// The last fallback report for `kind`: `Some(None)` when the choice is back in use.
fn fallback(reports: &[MediaReportKind], kind: AudioDeviceKind) -> Option<Option<FallbackReason>> {
    reports.iter().rev().find_map(|report| match report {
        MediaReportKind::DeviceFallback { device, reason } if *device == kind => Some(*reason),
        _ => None,
    })
}

fn capture(reports: &[MediaReportKind]) -> Option<CaptureState> {
    reports.iter().rev().find_map(|report| match report {
        MediaReportKind::MicCapture(state) => Some(*state),
        _ => None,
    })
}

#[tokio::test]
async fn a_muted_microphone_stays_closed_through_device_changes() {
    let host = Arc::new(Host::default());
    host.choose(AudioDeviceKind::Microphone, listed("usb-mic", 1));
    let mut call = start(&host).await;
    for _ in 0..2 {
        let reports = call.mic_state(MediaCommand::DevicesChanged).await;
        assert_eq!(capture(&reports), Some(CaptureState::Inactive));
    }
    host.choose(
        AudioDeviceKind::Microphone,
        DeviceChoice::Missing(id("usb-mic")),
    );
    let reports = call.mic_state(MediaCommand::DevicesChanged).await;
    assert_eq!(fallback(&reports, AudioDeviceKind::Microphone), None);
    assert!(
        !host.opened().iter().any(|name| name.contains("mic")),
        "{:?}",
        host.opened()
    );
}

#[tokio::test]
async fn a_device_change_never_opens_a_live_microphone_before_negotiation() {
    let host = Arc::new(Host::default());
    host.choose(AudioDeviceKind::Microphone, listed("usb-mic", 1));
    let settings = InitialMediaSettings {
        muted: false,
        ..InitialMediaSettings::default()
    };
    let mut call = start_with(&host, settings).await;
    let reports = call.mic_state(MediaCommand::DevicesChanged).await;
    assert_eq!(capture(&reports), Some(CaptureState::Inactive));
    assert_eq!(host.alive(), ["default-speaker"]);
}

#[tokio::test]
async fn the_microphone_follows_the_choice_and_the_default_stands_in_while_it_is_gone() {
    let host = Arc::new(Host::default());
    host.choose(AudioDeviceKind::Microphone, listed("mic-a", 1));
    let mut call = start(&host).await;
    let reports = call
        .mic_state(MediaCommand::SetMuted { muted: false })
        .await;
    assert_eq!(capture(&reports), Some(CaptureState::Active));
    assert_eq!(host.alive(), ["default-speaker", "mic-a"]);

    // Unrelated changes reopen nothing.
    call.mic_state(MediaCommand::DevicesChanged).await;
    assert_eq!(host.opened().len(), 2);

    host.choose(AudioDeviceKind::Microphone, listed("mic-b", 1));
    call.mic_state(MediaCommand::DevicesChanged).await;
    host.wait_alive(&["default-speaker", "mic-b"]).await;

    host.choose(
        AudioDeviceKind::Microphone,
        DeviceChoice::Missing(id("mic-b")),
    );
    let reports = call.mic_state(MediaCommand::DevicesChanged).await;
    assert_eq!(capture(&reports), Some(CaptureState::Active));
    assert_eq!(
        fallback(&reports, AudioDeviceKind::Microphone),
        Some(Some(FallbackReason::Disconnected))
    );
    host.wait_alive(&["default-speaker", "default-mic"]).await;

    host.choose(AudioDeviceKind::Microphone, listed("mic-b", 1));
    let reports = call.mic_state(MediaCommand::DevicesChanged).await;
    assert_eq!(fallback(&reports, AudioDeviceKind::Microphone), Some(None));
    host.wait_alive(&["default-speaker", "mic-b"]).await;

    // Muting closes it and ends the fallback question; unmuting opens the choice again.
    let reports = call.mic_state(MediaCommand::SetMuted { muted: true }).await;
    assert_eq!(capture(&reports), Some(CaptureState::Inactive));
    host.wait_alive(&["default-speaker"]).await;
}

#[tokio::test]
async fn a_chosen_microphone_that_fails_hands_over_to_the_default_until_it_is_listed_anew() {
    let host = Arc::new(Host::default());
    host.choose(AudioDeviceKind::Microphone, listed("flaky", 1));
    let mut call = start(&host).await;
    call.mic_state(MediaCommand::SetMuted { muted: false })
        .await;
    host.unplug("flaky");
    let reports = call
        .until(None, |kind| matches!(kind, MediaReportKind::MicCapture(_)))
        .await;
    assert_eq!(
        fallback(&reports, AudioDeviceKind::Microphone),
        Some(Some(FallbackReason::Disconnected))
    );
    assert_eq!(capture(&reports), Some(CaptureState::Active));
    host.wait_alive(&["default-speaker", "default-mic"]).await;

    // Still listed as it was (the catalog has not caught up): no reopen loop on the dead device.
    call.mic_state(MediaCommand::DevicesChanged).await;
    assert_eq!(host.opened().iter().filter(|n| *n == "flaky").count(), 1);
    host.wait_alive(&["default-speaker", "default-mic"]).await;

    // Listed anew (a quick reconnect, never seen unlisted): the call returns to it.
    host.choose(AudioDeviceKind::Microphone, listed("flaky", 2));
    let reports = call.mic_state(MediaCommand::DevicesChanged).await;
    assert_eq!(fallback(&reports, AudioDeviceKind::Microphone), Some(None));
    host.wait_alive(&["default-speaker", "flaky"]).await;

    // A second drop in the same call is a second fallback; unlisted, then listed, it returns.
    host.unplug("flaky");
    let reports = call
        .until(None, |kind| matches!(kind, MediaReportKind::MicCapture(_)))
        .await;
    assert_eq!(
        fallback(&reports, AudioDeviceKind::Microphone),
        Some(Some(FallbackReason::Disconnected))
    );
    host.choose(
        AudioDeviceKind::Microphone,
        DeviceChoice::Missing(id("flaky")),
    );
    call.mic_state(MediaCommand::DevicesChanged).await;
    host.wait_alive(&["default-speaker", "default-mic"]).await;
    host.choose(AudioDeviceKind::Microphone, listed("flaky", 3));
    let reports = call.mic_state(MediaCommand::DevicesChanged).await;
    assert_eq!(fallback(&reports, AudioDeviceKind::Microphone), Some(None));
    host.wait_alive(&["default-speaker", "flaky"]).await;
}

#[tokio::test]
async fn choosing_a_failed_device_again_makes_it_eligible_again() {
    let host = Arc::new(Host::default());
    host.choose(AudioDeviceKind::Microphone, listed("flaky", 1));
    let mut call = start(&host).await;
    call.mic_state(MediaCommand::SetMuted { muted: false })
        .await;
    host.unplug("flaky");
    let reports = call
        .until(None, |kind| matches!(kind, MediaReportKind::MicCapture(_)))
        .await;
    assert_eq!(
        fallback(&reports, AudioDeviceKind::Microphone),
        Some(Some(FallbackReason::Disconnected))
    );

    host.choose(AudioDeviceKind::Microphone, chosen_again("flaky", 1, 2));
    let reports = call.mic_state(MediaCommand::DevicesChanged).await;
    assert_eq!(fallback(&reports, AudioDeviceKind::Microphone), Some(None));
    host.wait_alive(&["default-speaker", "flaky"]).await;
}

#[tokio::test]
async fn a_listed_device_that_cannot_open_never_drops_the_working_default() {
    let host = Arc::new(Host::default());
    host.unopenable.lock().unwrap().push("broken".into());
    host.choose(AudioDeviceKind::Microphone, listed("broken", 1));
    let mut call = start(&host).await;
    let reports = call
        .mic_state(MediaCommand::SetMuted { muted: false })
        .await;
    assert_eq!(
        fallback(&reports, AudioDeviceKind::Microphone),
        Some(Some(FallbackReason::Unavailable))
    );
    for _ in 0..3 {
        let reports = call.mic_state(MediaCommand::DevicesChanged).await;
        assert_eq!(fallback(&reports, AudioDeviceKind::Microphone), None);
    }
    let defaults = host.opened().iter().filter(|n| *n == "default-mic").count();
    assert_eq!(defaults, 1, "{:?}", host.opened());
}

#[tokio::test]
async fn the_speaker_moves_mid_call_and_a_missing_choice_is_reported_from_the_start() {
    let host = Arc::new(Host::default());
    host.choose(
        AudioDeviceKind::Speaker,
        DeviceChoice::Missing(id("headset")),
    );
    let mut call = start(&host).await;
    let reports = call
        .until(None, |kind| {
            matches!(kind, MediaReportKind::DeviceFallback { .. })
        })
        .await;
    assert_eq!(
        fallback(&reports, AudioDeviceKind::Speaker),
        Some(Some(FallbackReason::Unavailable))
    );
    assert_eq!(host.alive(), ["default-speaker"]);

    host.choose(AudioDeviceKind::Speaker, listed("headset", 1));
    let reports = call.mic_state(MediaCommand::DevicesChanged).await;
    assert_eq!(
        fallback(&reports, AudioDeviceKind::Speaker),
        Some(None),
        "{reports:?}"
    );
    host.wait_alive(&["headset"]).await;

    host.choose(AudioDeviceKind::Speaker, listed("monitor", 1));
    call.mic_state(MediaCommand::DevicesChanged).await;
    host.wait_alive(&["monitor"]).await;
}
