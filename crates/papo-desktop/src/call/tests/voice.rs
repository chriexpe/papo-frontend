//! Voice and video in the call state: what a Join carries, how a call under way is brought to
//! the settings (fenced to it, and only while its own view differs), the device changes passed
//! on, and when a warning is said as a notice.

use std::time::Instant;

use papo_sdk::{
    AudioDeviceKind, AudioProcessing, CallAttemptId, CallPhase, CallSettings, CallWarning,
    FallbackReason, LocalAudio, LocalVolumes,
};
use papo_sdk_ui::ClientCall;

use super::super::fixtures::{active, channel, me};
use super::super::{CallNotice, CallState, Control, Effect, Event, VoicePrefs};
use super::{effects, with_room};

fn prefs() -> VoicePrefs {
    VoicePrefs {
        volumes: LocalVolumes::new(70, 150),
        processing: AudioProcessing {
            echo_cancellation: false,
            noise_suppression: true,
            ..AudioProcessing::default()
        },
        join_mic_off: true,
        input: papo_sdk::InputSettings::default(),
    }
}

/// Attempt `attempt` on `channel(1)`, alone, with `warnings`, running as `settings` say.
fn call(attempt: u64, warnings: &[CallWarning], settings: Option<CallSettings>) -> ClientCall {
    let mut call = active(
        me(),
        attempt,
        channel(1),
        CallPhase::Connected,
        LocalAudio::Live,
        &[],
        &[],
    );
    if let ClientCall::Active(view) = &mut call {
        view.warnings = warnings.to_vec();
        if let Some(settings) = settings {
            view.settings = settings;
        }
    }
    call
}

fn controls(sent: &[Effect]) -> Vec<Control> {
    sent.iter()
        .filter_map(|effect| match effect {
            Effect::Control {
                account,
                attempt,
                control,
            } => {
                assert_eq!(*account, me());
                assert_eq!(*attempt, CallAttemptId::from_raw(7), "fenced to the call");
                Some(control.clone())
            }
            _ => None,
        })
        .collect()
}

fn notices(sent: &[Effect]) -> Vec<CallNotice> {
    sent.iter()
        .filter_map(|effect| match effect {
            Effect::Notice(notice) => Some(*notice),
            _ => None,
        })
        .collect()
}

#[test]
fn a_join_carries_the_volumes_and_processing_and_starts_as_join_with_the_microphone_off_says() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(Event::VoiceSet(prefs()), t0);
    assert!(!state.join_mic(), "the microphone starts off");
    let sent = effects(
        &mut state,
        Event::JoinPressed {
            account: me(),
            channel: channel(1),
        },
        t0,
    );
    let [Effect::Join { settings, .. }] = sent.as_slice() else {
        panic!("one Join: {sent:?}");
    };
    assert_eq!(settings.volumes, prefs().volumes);
    assert_eq!(settings.processing, prefs().processing);
    assert_eq!(settings.audio, LocalAudio::MicOff);
}

#[test]
fn a_call_under_way_is_brought_to_the_settings_until_its_view_says_so() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(Event::ClientPosted(Some(call(7, &[], None))), t0);
    let sent = effects(&mut state, Event::VoiceSet(prefs()), t0);
    assert_eq!(
        controls(&sent),
        [
            Control::InputVolume(70),
            Control::OutputVolume(150),
            Control::Processing(prefs().processing),
        ]
    );
    // Not yet applied: the next view asks again; once it runs so, nothing more is sent.
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[], None))),
        t0,
    );
    assert_eq!(controls(&sent).len(), 3);
    let running = CallSettings {
        audio: LocalAudio::Live,
        volumes: prefs().volumes,
        processing: prefs().processing,
        ..CallSettings::default()
    };
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[], Some(running)))),
        t0,
    );
    assert_eq!(controls(&sent), []);
}

#[test]
fn a_device_change_reaches_only_the_call_under_way() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    assert_eq!(effects(&mut state, Event::DevicesChanged, t0), []);
    state.step(Event::ClientPosted(Some(call(7, &[], None))), t0);
    let sent = effects(&mut state, Event::DevicesChanged, t0);
    assert_eq!(controls(&sent), [Control::DevicesChanged]);
}

#[test]
fn a_warning_is_said_once_while_it_holds_and_again_when_it_comes_back() {
    let t0 = Instant::now();
    let mut state: CallState = with_room(t0);
    let gone = CallWarning::MicrophoneFellBack(FallbackReason::Disconnected);
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[gone], None))),
        t0,
    );
    assert_eq!(
        notices(&sent),
        [CallNotice::FellBack {
            device: AudioDeviceKind::Microphone,
            reason: FallbackReason::Disconnected,
        }]
    );
    // A mute and an unmute post views that still hold it: nothing is said again.
    for audio in [LocalAudio::MicOff, LocalAudio::Live] {
        let mut muted = call(7, &[gone], None);
        if let ClientCall::Active(view) = &mut muted {
            view.settings.audio = audio;
        }
        assert_eq!(
            notices(&effects(&mut state, Event::ClientPosted(Some(muted)), t0)),
            []
        );
    }
    // The device came back, then went again: said again.
    state.step(Event::ClientPosted(Some(call(7, &[], None))), t0);
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[gone], None))),
        t0,
    );
    assert_eq!(notices(&sent).len(), 1);
    // Reconnecting is the pill's to say, not a notice.
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[gone, CallWarning::IceDisconnected], None))),
        t0,
    );
    assert_eq!(notices(&sent), []);
}

#[test]
fn each_attempt_says_its_own_warnings() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    let none = [CallWarning::MicrophoneUnavailable];
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &none, None))),
        t0,
    );
    assert_eq!(notices(&sent), [CallNotice::NoMicrophone]);
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(8, &none, None))),
        t0,
    );
    assert_eq!(
        notices(&sent),
        [CallNotice::NoMicrophone],
        "a new call says it again"
    );
}

#[test]
fn a_volume_or_device_change_keeps_the_microphone_set_on_the_stage_before_join() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(Event::JoinMicPressed, t0);
    assert!(!state.join_mic(), "turned off on the stage");
    let louder = VoicePrefs {
        volumes: LocalVolumes::new(100, 150),
        ..VoicePrefs::default()
    };
    state.step(Event::VoiceSet(louder), t0);
    assert!(!state.join_mic(), "a volume changed keeps it off");
    state.step(
        Event::VoiceSet(VoicePrefs {
            join_mic_off: true,
            ..louder
        }),
        t0,
    );
    state.step(Event::VoiceSet(louder), t0);
    assert!(
        state.join_mic(),
        "Join with the microphone off turned off resets it"
    );
}
