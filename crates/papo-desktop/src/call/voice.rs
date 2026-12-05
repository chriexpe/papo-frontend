//! The person's own call audio (`docs/design.md` §17.9) as [`CallState`] applies it: the input
//! and output volume, the processing and the input mode a Join carries and a call under way is brought to, the
//! microphone a Join starts with, a device choice passed on to the call, and the notices a call's
//! warnings call for (§17.6).
//!
//! Owns these rules only. The call's own view says what it runs, so a control is sent while the
//! view differs, as `volumes` does for each person; nothing applied is tracked. A notice is said
//! once each time its warning appears in an attempt: the SDK keeps a warning while it holds, so a
//! mute and unmute that changes nothing says nothing again, and a device lost a second time is
//! said again.

use papo_sdk::{
    AudioDeviceKind, AudioProcessing, CallWarning, FallbackReason, InputSettings, LocalVolumes,
};
use papo_sdk_ui::ActiveCallView;
use rune::machine::Effects;

use super::{CallState, Control, Effect};

/// What Voice and video sets for calls: by default the SDK's (full volumes, both processings
/// on) with the microphone on at Join.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct VoicePrefs {
    pub(crate) volumes: LocalVolumes,
    pub(crate) processing: AudioProcessing,
    /// Input mode and its settings.
    pub(crate) input: InputSettings,
    /// Each Join starts with the microphone off.
    pub(crate) join_mic_off: bool,
}

/// A notice a call's warning calls for (§17.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CallNotice {
    /// No microphone could be opened: the call goes on listen-only.
    NoMicrophone,
    /// The system default stands in for the chosen `device`: it wasn't there at Join or when
    /// chosen (`Unavailable`), or it went away during the call (`Disconnected`).
    FellBack {
        device: AudioDeviceKind,
        reason: FallbackReason,
    },
    /// Echo cancellation and noise suppression failed and stay off for the rest of the call.
    ProcessingOff,
    /// Automatic speech detection failed; the microphone sends continuously for the rest of the
    /// call.
    SpeechDetectionOff,
    /// The camera couldn't be used: another app holds it (`busy`), or it couldn't start or be
    /// sent. It is off again.
    CameraFailed { busy: bool },
    /// Turning the camera on was refused before it could start: access declined, no camera, or
    /// no way to reach one (the shell's, from the Camera portal's answer).
    CameraRefused(crate::camera_source::Refusal),
    /// Your screen couldn't be shared (it couldn't start or be sent, or the portal failed).
    ShareFailed,
    /// This system has no way to share a screen (no `ScreenCast` portal).
    ShareUnreachable,
}

impl CallNotice {
    /// Which says most, when several appear at once (the notice pill holds one): no
    /// microphone, then the camera or a share (each follows a press), then a microphone standing
    /// in, then a speaker, then processing.
    pub(crate) fn rank(self) -> u8 {
        match self {
            CallNotice::NoMicrophone => 0,
            CallNotice::CameraFailed { .. }
            | CallNotice::CameraRefused(_)
            | CallNotice::ShareFailed
            | CallNotice::ShareUnreachable => 1,
            CallNotice::FellBack {
                device: AudioDeviceKind::Microphone,
                ..
            } => 2,
            CallNotice::FellBack { .. } => 3,
            CallNotice::ProcessingOff => 4,
            CallNotice::SpeechDetectionOff => 5,
        }
    }

    fn of(warning: CallWarning) -> Option<CallNotice> {
        match warning {
            CallWarning::MicrophoneUnavailable => Some(CallNotice::NoMicrophone),
            CallWarning::MicrophoneFellBack(reason) => Some(CallNotice::FellBack {
                device: AudioDeviceKind::Microphone,
                reason,
            }),
            CallWarning::SpeakerFellBack(reason) => Some(CallNotice::FellBack {
                device: AudioDeviceKind::Speaker,
                reason,
            }),
            CallWarning::AudioProcessingUnavailable => Some(CallNotice::ProcessingOff),
            CallWarning::SpeechDetectionUnavailable => Some(CallNotice::SpeechDetectionOff),
            CallWarning::CameraBusy => Some(CallNotice::CameraFailed { busy: true }),
            CallWarning::CameraUnavailable => Some(CallNotice::CameraFailed { busy: false }),
            CallWarning::ScreenShareFailed => Some(CallNotice::ShareFailed),
            // The pill and the stage say Reconnecting; the rest say nothing.
            _ => None,
        }
    }
}

impl CallState {
    /// Voice and video changed: the next Join starts as it says, and the call under way is
    /// brought to it.
    pub(super) fn voice_set(&mut self, prefs: VoicePrefs) -> Effects<Effect> {
        let join_mic_changed = prefs.join_mic_off != self.voice.join_mic_off;
        self.voice = prefs;
        self.join_mic_default = !prefs.join_mic_off;
        // Only Join with the microphone off resets the stage's choice: a volume or device
        // changed meanwhile keeps the microphone as it was set there.
        if join_mic_changed && self.joining.is_none() {
            self.join_mic = self.join_mic_default;
        }
        match self.active() {
            Some(active) => self.voice_for(active),
            None => Effects::none(),
        }
    }

    /// The controls that bring `active` to Voice and video's volumes and processing, while its
    /// own view says otherwise.
    pub(super) fn voice_for(&self, active: &ActiveCallView) -> Effects<Effect> {
        let wanted = self.voice;
        let runs = active.settings;
        let mut controls = Vec::new();
        if runs.volumes.input_percent != wanted.volumes.input_percent {
            controls.push(Control::InputVolume(wanted.volumes.input_percent));
        }
        if runs.volumes.output_percent != wanted.volumes.output_percent {
            controls.push(Control::OutputVolume(wanted.volumes.output_percent));
        }
        if runs.processing != wanted.processing {
            controls.push(Control::Processing(wanted.processing));
        }
        if runs.input != wanted.input {
            controls.push(Control::Input(wanted.input));
        }
        let mut effects = Effects::none();
        effects.extend(controls.into_iter().map(|control| Effect::Control {
            account: active.account,
            attempt: active.attempt,
            control,
        }));
        effects
    }

    /// The microphone or speaker choice, or the devices present, changed: the call under way
    /// reopens what should change.
    pub(super) fn devices_changed(&self) -> Effects<Effect> {
        match self.active() {
            Some(active) => Effects::one(Effect::Control {
                account: active.account,
                attempt: active.attempt,
                control: Control::DevicesChanged,
            }),
            None => Effects::none(),
        }
    }

    /// The notices for `active`'s warnings that appeared since its last view.
    pub(super) fn notices_for(&mut self, active: &ActiveCallView) -> Effects<Effect> {
        let before = match self.warned.take() {
            Some((attempt, warnings)) if attempt == active.attempt => warnings,
            _ => Vec::new(),
        };
        let mut effects = Effects::none();
        effects.extend(
            active
                .warnings
                .iter()
                .filter(|warning| !before.contains(warning))
                .filter_map(|warning| CallNotice::of(*warning))
                .map(Effect::Notice),
        );
        self.warned = Some((active.attempt, active.warnings.clone()));
        effects
    }
}
