//! Handle-based public API (`Calls`, `CallHandle`) over `SessionCalls`.
//! Each `CallHandle` belongs to one attempt and becomes inert when it ends.

use crate::{AccountId, ClientHandle, Session, Uuid, observable::StateCell};
use std::sync::Arc;
use tokio::sync::watch;

use super::{
    controls,
    coordinator::SessionCalls,
    input::InputSettings,
    lease::ClientCallStatus,
    media_port::VideoDestination,
    mic_gate,
    model::{
        AudioProcessing, AudioTarget, CallAttemptId, CallEndReason, CallError, CallSettings,
        CallSnapshot, NoiseSuppressionLevel, RoomsSnapshot, VideoKind, VideoTarget,
    },
    push_to_talk::PushToTalkSource,
    startup::SessionIceFetcher,
};

/// Account-scoped call entry point returned by `Session::calls()`.
#[derive(Clone)]
pub struct Calls {
    session: Session,
}

impl Calls {
    pub(crate) fn new(session: Session) -> Self {
        Self { session }
    }

    /// Subscribes to live voice rooms for this account, filtered by admitted `connect_voice`.
    ///
    /// Accounts without a media engine factory can still watch voice rooms.
    /// Clone the snapshot or drop its watch borrow before calling SDK controls.
    #[must_use]
    pub fn subscribe_rooms(&self) -> watch::Receiver<RoomsSnapshot> {
        self.session.inner.calls.rooms_cell.subscribe()
    }

    /// Subscribes to this session's active call snapshot (`None` when idle or ended).
    ///
    /// Clone the snapshot or drop its watch borrow before calling SDK controls.
    #[must_use]
    pub fn subscribe_active(&self) -> watch::Receiver<Option<CallSnapshot>> {
        self.session.inner.calls.active_cell.subscribe()
    }

    /// Joins `channel` on this session's socket, returning a `CallHandle` immediately.
    ///
    /// `settings` is how the person arrives (microphone, sound, camera), as chosen before Join;
    /// `CallSettings::default()` arrives with the microphone and camera off.
    ///
    /// Leaving a previous call on this same account and joining `channel` run back-to-back on
    /// the same socket with no barrier timer or socket rotation. Joining while another account
    /// holds the client-wide lease returns `CallError::Busy`; use `ClientHandle::switch_call`.
    ///
    /// # Errors
    /// Returns typed precondition or lease failures (`Busy`, `Offline`, `Forbidden`,
    /// `PermissionUnknown`, `NotVoiceChannel`, `MediaUnavailable`, `ReleasePending`, `Closed`).
    pub fn join(&self, channel: Uuid, settings: CallSettings) -> Result<CallHandle, CallError> {
        let media_factory = self.session.client.inner.config.media_engine.clone();
        let ice_fetcher = Arc::new(SessionIceFetcher {
            client: self.session.client.clone(),
            session: Arc::clone(&self.session.inner),
        });
        let (attempt, snapshot_cell) = self.session.inner.calls.join(
            channel,
            settings,
            media_factory,
            ice_fetcher,
            &self.session.client.inner.runtime,
            &self.session.inner.root,
        )?;
        Ok(CallHandle {
            account: self.session.account(),
            attempt,
            calls: Arc::clone(&self.session.inner.calls),
            snapshot_cell,
            runtime: self.session.client.inner.runtime.clone(),
        })
    }

    /// Reattaches to this session's currently active call attempt after navigation or view rebuild.
    #[must_use]
    pub fn active(&self) -> Option<CallHandle> {
        let (attempt, snapshot_cell) = self.session.inner.calls.active_attempt_handle_parts()?;
        Some(CallHandle {
            account: self.session.account(),
            attempt,
            calls: Arc::clone(&self.session.inner.calls),
            snapshot_cell,
            runtime: self.session.client.inner.runtime.clone(),
        })
    }
}

/// Handle to a single call attempt; goes permanently inert when that attempt ends.
///
/// Release platform-owned resources such as audio focus and the foreground service through
/// an ownership-checked operation scoped to the acquiring [account](Self::account) and
/// [attempt](Self::attempt). A callback from an older attempt must never release resources
/// owned by a newer call.
#[derive(Clone)]
pub struct CallHandle {
    account: AccountId,
    pub(super) attempt: CallAttemptId,
    pub(super) calls: Arc<SessionCalls>,
    snapshot_cell: Arc<StateCell<CallSnapshot>>,
    pub(super) runtime: tokio::runtime::Handle,
}

impl CallHandle {
    #[cfg(test)]
    pub(crate) fn from_parts(
        account: AccountId,
        attempt: CallAttemptId,
        calls: Arc<SessionCalls>,
        snapshot_cell: Arc<StateCell<CallSnapshot>>,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        Self {
            account,
            attempt,
            calls,
            snapshot_cell,
            runtime,
        }
    }

    /// Account owning this attempt.
    #[must_use]
    pub const fn account(&self) -> AccountId {
        self.account
    }

    /// Identifies this attempt. Compare it together with [account](Self::account) when
    /// checking ownership of a platform resource.
    #[must_use]
    pub const fn attempt(&self) -> CallAttemptId {
        self.attempt
    }

    /// Current state snapshot for this attempt.
    #[must_use]
    pub fn snapshot(&self) -> CallSnapshot {
        self.snapshot_cell.borrow().clone()
    }

    /// Subscribes to state updates for this attempt; closes once `CallPhase::Ended` is published.
    ///
    /// Clone the snapshot or drop its watch borrow before calling SDK controls.
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<CallSnapshot> {
        self.snapshot_cell.subscribe()
    }

    /// Leaves this attempt; safe and idempotent if the attempt has already ended.
    pub fn leave(&self) {
        controls::leave_attempt(
            &self.calls,
            self.attempt,
            CallEndReason::LocalLeave,
            &self.runtime,
        );
    }

    /// Turns the microphone off or on. On while sound is off brings sound back too.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_muted(&self, muted: bool) -> Result<(), CallError> {
        controls::set_muted(&self.calls, self.attempt, muted, &self.runtime)
    }

    /// Turns the call's sound off (the microphone goes off with it) or back on (the microphone
    /// returns to how it was before). Only the call's sound: other playback is unaffected, and
    /// the server learns only that the microphone is muted.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_sound_off(&self, off: bool) -> Result<(), CallError> {
        controls::set_sound_off(&self.calls, self.attempt, off, &self.runtime)
    }

    /// Sets the input volume: the microphone's gain, in percent (`0..=200`, `100` unchanged),
    /// before anything is sent. Local only.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_input_volume(&self, percent: u16) -> Result<(), CallError> {
        controls::set_volumes(
            &self.calls,
            self.attempt,
            |volumes| volumes.with_input(percent),
            &self.runtime,
        )
    }

    /// Sets the output volume: the call's sound as a whole, in percent (`0..=200`, `100`
    /// unchanged). Per-person gain (`set_playback`) applies before it, sound off after it; other
    /// sounds the client plays are unaffected. Local only.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_output_volume(&self, percent: u16) -> Result<(), CallError> {
        controls::set_volumes(
            &self.calls,
            self.attempt,
            |volumes| volumes.with_output(percent),
            &self.runtime,
        )
    }

    /// Turns echo cancellation on or off: whether the call's own sound, played by the speaker, is
    /// removed from what the microphone sends. Local only.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_echo_cancellation(&self, on: bool) -> Result<(), CallError> {
        controls::set_processing(
            &self.calls,
            self.attempt,
            |processing| AudioProcessing {
                echo_cancellation: on,
                ..processing
            },
            &self.runtime,
        )
    }

    /// Turns noise suppression on or off: whether steady background noise is reduced in what the
    /// microphone sends. Local only.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_noise_suppression(&self, on: bool) -> Result<(), CallError> {
        controls::set_processing(
            &self.calls,
            self.attempt,
            |processing| AudioProcessing {
                noise_suppression: on,
                ..processing
            },
            &self.runtime,
        )
    }

    /// Sets how aggressively noise suppression runs when enabled. Local only.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_noise_suppression_level(
        &self,
        level: NoiseSuppressionLevel,
    ) -> Result<(), CallError> {
        controls::set_processing(
            &self.calls,
            self.attempt,
            |processing| AudioProcessing {
                noise_suppression_level: level,
                ..processing
            },
            &self.runtime,
        )
    }

    /// Sets the input mode (voice activity or push to talk) and its settings, clamped to their
    /// ranges. Changing the mode ends push to talk held under the old one. Local only.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_input(&self, input: InputSettings) -> Result<(), CallError> {
        mic_gate::set_input(&self.calls, self.attempt, input, &self.runtime)
    }

    /// `source` (a key, a global shortcut) went down: in push to talk, the microphone is sent
    /// while it holds. A key's repeats may come too; they change nothing. Ignored while the
    /// microphone is off, the sound is off or the mode is voice activity: a press never turns
    /// a microphone on.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn press_push_to_talk(&self, source: PushToTalkSource) -> Result<(), CallError> {
        mic_gate::press(&self.calls, self.attempt, source, &self.runtime)
    }

    /// `source` let go: sending stops after the release delay, unless another source still
    /// holds or one is pressed again first. A release from a source that holds nothing (a
    /// duplicate, a stale one) changes nothing.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn release_push_to_talk(&self, source: PushToTalkSource) -> Result<(), CallError> {
        mic_gate::release(&self.calls, self.attempt, source, &self.runtime)
    }

    /// `source` can no longer tell when it lets go (its key changed or was removed, its window
    /// lost the focus, its registration ended): its hold ends now, without the release delay.
    /// Give its replacement a new `PushToTalkSource`.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn cancel_push_to_talk(&self, source: PushToTalkSource) -> Result<(), CallError> {
        mic_gate::cancel(&self.calls, self.attempt, source, &self.runtime)
    }

    /// Tells the media engine that the microphone or speaker choice, or the list of devices,
    /// changed. Call it on every change of either, and when the user chooses a device again. The
    /// engine reopens only what should change, and never opens a muted microphone. A chosen
    /// device that is missing, or a chosen microphone that fails, is replaced by the system
    /// default, shown as `CallWarning::MicrophoneFellBack` or `SpeakerFellBack` until it is back:
    /// `Unavailable` when it was not there to use, `Disconnected` when it went away mid-call.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn devices_changed(&self) -> Result<(), CallError> {
        controls::devices_changed(&self.calls, self.attempt, &self.runtime)
    }

    /// Sets independent local receiver playback gain (`0..=200`) and mute for one of a
    /// participant's audio sources. A microphone setting never changes their screen-share audio,
    /// and neither changes the sender's mute or speaking state.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_playback(
        &self,
        target: AudioTarget,
        gain_percent: u16,
        muted: bool,
    ) -> Result<(), CallError> {
        controls::set_playback(
            &self.calls,
            self.attempt,
            target,
            gain_percent,
            muted,
            &self.runtime,
        )
    }

    /// Updates the ordered set of remote video streams currently wanted by the UI.
    /// Withdrawn streams detach locally without waiting for the server; bindings are retained
    /// for later visibility, and audio playback is unaffected.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_video_interest(&self, targets: Vec<VideoTarget>) -> Result<(), CallError> {
        controls::set_video_interest(&self.calls, self.attempt, targets, &self.runtime)
    }

    /// Sets whose screen-share sound to receive, highest priority first; video interest is
    /// untouched, so a share is heard whether or not its picture is wanted.
    ///
    /// A publisher is subscribed only while they send their share's sound (`screen_audio` in
    /// their device state), and at most two at once (the call's screen-audio receive lines):
    /// the first ones in this order win, and a later one waits until one of them stops or is
    /// withdrawn. A publisher left out is unsubscribed, and their share's sound is silenced at
    /// once, without waiting for the server. Never subscribes this account's own share. The
    /// interest lasts for this attempt: a share that stops and starts again is subscribed again.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_screen_audio_interest(&self, publishers: Vec<Uuid>) -> Result<(), CallError> {
        controls::set_screen_audio_interest(&self.calls, self.attempt, publishers, &self.runtime)
    }

    /// Attaches a host video destination to `(participant, kind)`.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn bind_video(
        &self,
        participant: Uuid,
        kind: VideoKind,
        destination: Arc<dyn VideoDestination>,
    ) -> Result<(), CallError> {
        controls::bind_video(
            &self.calls,
            self.attempt,
            participant,
            kind,
            destination,
            &self.runtime,
        )
    }

    /// Detaches and revokes any host video destination bound to `(participant, kind)`.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn unbind_video(&self, participant: Uuid, kind: VideoKind) -> Result<(), CallError> {
        controls::unbind_video(&self.calls, self.attempt, participant, kind, &self.runtime)
    }

    /// Platform host callback: OS audio focus was lost (mutes this attempt only).
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn on_audio_focus_lost(&self) -> Result<(), CallError> {
        controls::on_audio_focus_lost(&self.calls, self.attempt, &self.runtime)
    }

    /// Platform host callback: OS audio focus was regained (never unmutes automatically).
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn on_audio_focus_regained(&self) -> Result<(), CallError> {
        controls::on_audio_focus_regained(&self.calls, self.attempt, &self.runtime)
    }

    /// Platform host callback: OS stopped the call service (ends this attempt only).
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn on_host_terminated(&self) -> Result<(), CallError> {
        if controls::leave_attempt(
            &self.calls,
            self.attempt,
            CallEndReason::HostTerminated,
            &self.runtime,
        ) {
            Ok(())
        } else {
            Err(CallError::Ended)
        }
    }
}

impl Session {
    /// Returns this account's call control and room-observation entry point.
    #[must_use]
    pub fn calls(&self) -> Calls {
        Calls::new(self.clone())
    }
}

impl ClientHandle {
    /// Watches the client's one call: which account, attempt and channel hold it, and how the
    /// last one ended.
    ///
    /// This is the client-wide call lease itself, read-only, published by the transition that
    /// starts or ends an attempt. A watch keeps only the latest status, so intermediate holders
    /// can be skipped, but an ending is kept until the next attempt starts: an attempt that
    /// fails before anyone looks is still seen. It closes with the client. Reach a live call
    /// through that account's [`Calls::active`].
    #[must_use]
    pub fn subscribe_client_call(&self) -> watch::Receiver<ClientCallStatus> {
        self.inner.call_lease.subscribe_status()
    }

    /// Returns the currently active call across all accounts, if any.
    #[must_use]
    pub fn active_call(&self) -> Option<(AccountId, CallHandle)> {
        let lease = self.inner.call_lease.active()?;
        let session = self.session(lease.account).ok()?;
        let handle = session.calls().active()?;
        Some((lease.account, handle))
    }
}
