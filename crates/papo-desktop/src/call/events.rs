//! What moves [`CallState`](super::CallState) ([`Event`]) and what it asks of the shell
//! ([`Effect`]), with the controls a call under way takes ([`Control`]), each fenced by the shell
//! to the account and attempt it was made for (`control`).
//!
//! Owns these shapes only; what each does is `call`'s and its parts'.

use papo_sdk::{
    AccountId, AudioProcessing, AudioTarget, CallAttemptId, CallError, CallSettings, InputSettings,
    PlaybackSettings, PushToTalkSource, Uuid,
};
use papo_sdk_ui::{CallView, ClientCall};

use super::voice::{CallNotice, VoicePrefs};

/// What happened, for [`CallState::step`](super::CallState::step).
#[derive(Debug)]
pub(crate) enum Event {
    /// The client's call now.
    ClientPosted(Option<ClientCall>),
    /// An account's rooms and voice access now; `None` once its session closed.
    AccountPosted(AccountId, Option<CallView>),
    /// Join was pressed on `channel`'s stage, shown for `account`.
    JoinPressed { account: AccountId, channel: Uuid },
    /// The SDK answered Join number `join`: the attempt it started, or why none did.
    JoinAnswered {
        join: u64,
        result: Result<CallAttemptId, CallError>,
    },
    /// The stage's microphone before Join: how the call will be joined.
    JoinMicPressed,
    /// The stage's camera before Join: whether the call is joined with it on. Turning it on
    /// needs the camera's access, which the shell asks for first.
    JoinCameraPressed,
    /// The call's camera control. Turning it on needs the camera's access, which the shell has
    /// by the time it steps this.
    CameraPressed,
    /// The call's microphone control.
    MicPressed,
    /// The call's sound control.
    SoundPressed,
    /// A push-to-talk key or shortcut went down, came up, or was lost (`call_keys`).
    PushToTalk(PushToTalkInput),
    /// Leave, on `channel`'s stage seen from `account`: the Join on its way there, or the call
    /// there.
    LeavePressed { account: AccountId, channel: Uuid },
    /// Try again or Rejoin on the pill of the ending of `account`'s `attempt`.
    RetryPressed {
        account: AccountId,
        attempt: CallAttemptId,
    },
    /// ✕ on the pill of the ending of `account`'s `attempt`.
    EndingDismissed {
        account: AccountId,
        attempt: CallAttemptId,
    },
    /// The window moved to another conversation, from call channel `from`'s stage if it was
    /// one.
    MovedOn { from: Option<(AccountId, Uuid)> },
    /// The pointer came onto the call pill or its card opened (`true`), or both are over: who
    /// it shows as talking holds until then.
    TalkersHeld(bool),
    /// The pointer came onto a list of the call's people (the people list, the card's people)
    /// showing this order (`Some`), or left it (`None`): the order holds until then, so a row
    /// never moves under the pointer.
    OrderHeld(Option<Vec<Uuid>>),
    /// A person's voice's or share's sound's volume for you, set in their menu.
    VolumeSet {
        target: AudioTarget,
        playback: PlaybackSettings,
    },
    /// Voice and video's volumes, processing or Join microphone changed.
    VoiceSet(VoicePrefs),
    /// The microphone or speaker chosen, or the devices present, changed.
    DevicesChanged,
    /// Time passed: a ring's hold or a recent talker's window may have run out.
    Tick,
}

/// What the shell does for an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Join `channel` on `account`, moving the client's call there (`switch_call`).
    Join {
        join: u64,
        account: AccountId,
        channel: Uuid,
        settings: CallSettings,
    },
    /// Give up Join number `join`; a call it already started is left.
    CancelJoin { join: u64 },
    /// A control for the call `account` and `attempt` were on screen for.
    Control {
        account: AccountId,
        attempt: CallAttemptId,
        control: Control,
    },
    /// A call started: media sound pauses (§17.5).
    QuietMedia,
    /// A call's warning calls for a notice (§17.6).
    Notice(CallNotice),
}

/// A control on a call under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    /// Turn the microphone off (`true`) or on.
    Mute(bool),
    /// Turn the call's sound off (`true`) or on.
    SoundOff(bool),
    /// Turn the camera on (`true`) or off.
    Camera(bool),
    /// Leave the call.
    Leave,
    /// Receive these people's shares' sound, those first in the list first (§17, share sound).
    ShareSound(Vec<Uuid>),
    /// Play a person's voice or share's sound at this gain and mute for you.
    Playback {
        target: AudioTarget,
        playback: PlaybackSettings,
    },
    /// The microphone's gain, 0–200 %.
    InputVolume(u16),
    /// The call's sound as a whole, 0–200 %.
    OutputVolume(u16),
    /// Echo cancellation and noise suppression.
    Processing(AudioProcessing),
    /// The device choice or the devices present changed: the call reopens what should change.
    DevicesChanged,
    /// Input mode and its settings.
    Input(InputSettings),
    /// A push-to-talk key or shortcut.
    PushToTalk(PushToTalkInput),
}

/// What an input that holds push to talk did (`call_keys`); the SDK holds it per source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PushToTalkInput {
    /// Went down, or repeats while held.
    Pressed(PushToTalkSource),
    /// Came up: sending stops after the release delay.
    Released(PushToTalkSource),
    /// Can't say when it comes up anymore (focus lost, key changed): stops now.
    Lost(PushToTalkSource),
}
