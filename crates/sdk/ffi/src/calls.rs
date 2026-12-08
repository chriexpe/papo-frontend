//! Attempt-scoped call controls and cancellable observation; all coordination is SDK-owned.

use crate::{
    call_errors::FfiCallError,
    call_native::{FfiScreenSource, FfiVideoDestination},
    call_settings::{FfiCallSettings, FfiCameraFacing, FfiInputSettings, FfiNoiseSuppressionLevel},
    call_snapshot::FfiCallSnapshot,
    call_video::{FfiAudioSource, FfiVideoKind},
    error::FfiError,
    identity::{FfiAccountId, parse_uuid},
    session::FfiSession,
    subscription::Watch,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// One exact SDK call attempt. Dropping a view handle does not leave a continuing call.
#[derive(uniffi::Object)]
pub struct FfiCall {
    inner: sdk::CallHandle,
}

impl FfiCall {
    /// Wraps an SDK attempt for the same native library's host integration.
    #[must_use]
    pub fn from_sdk(inner: sdk::CallHandle) -> Arc<Self> {
        Arc::new(Self { inner })
    }

    /// Native integrations use the same SDK attempt as Kotlin, never a parallel coordinator.
    #[must_use]
    pub fn native_handle(&self) -> &sdk::CallHandle {
        &self.inner
    }
}

/// Consumer-requested video interest; SDK owns subscription pacing and route attribution.
#[derive(Clone, uniffi::Record)]
pub struct FfiVideoTarget {
    /// Publisher UUID.
    pub user_id: String,
    /// Camera or screen source.
    pub kind: FfiVideoKind,
}

#[uniffi::export]
impl FfiCall {
    /// Account owning the attempt.
    #[must_use]
    pub fn account(&self) -> FfiAccountId {
        self.inner.account().into()
    }
    /// Monotonic attempt identity, compared together with account identity.
    #[must_use]
    pub fn attempt(&self) -> u64 {
        self.inner.attempt().raw()
    }
    /// Current state of this attempt, including its terminal state after ending.
    #[must_use]
    pub fn snapshot(&self) -> FfiCallSnapshot {
        self.inner.snapshot().into()
    }
    /// Atomic initial state followed by coalesced SDK state updates.
    #[must_use]
    pub fn subscribe(&self) -> Arc<FfiCallSubscription> {
        Arc::new(FfiCallSubscription {
            inner: Watch::new(self.inner.subscribe()),
        })
    }
    /// Requests leaving this attempt. Native release is not implied by this returning.
    pub fn leave(&self) {
        self.inner.leave();
    }
    /// Sets hard mute, releasing capture according to the SDK media contract.
    ///
    /// # Errors
    /// Returns the SDK lifecycle or native-media refusal for this exact attempt.
    pub fn set_muted(&self, muted: bool) -> Result<(), FfiCallError> {
        self.inner.set_muted(muted).map_err(Into::into)
    }
    /// Sets call-only sound off and lets the SDK apply the microphone restore rule.
    ///
    /// # Errors
    /// Returns the SDK lifecycle or native-media refusal for this exact attempt.
    pub fn set_sound_off(&self, off: bool) -> Result<(), FfiCallError> {
        self.inner.set_sound_off(off).map_err(Into::into)
    }
    /// Changes microphone gain, in percent.
    ///
    /// # Errors
    /// Returns an invalid-setting or exact-attempt lifecycle refusal from the SDK.
    pub fn set_input_volume(&self, percent: u16) -> Result<(), FfiCallError> {
        self.inner.set_input_volume(percent).map_err(Into::into)
    }
    /// Changes call-output gain, in percent.
    ///
    /// # Errors
    /// Returns an invalid-setting or exact-attempt lifecycle refusal from the SDK.
    pub fn set_output_volume(&self, percent: u16) -> Result<(), FfiCallError> {
        self.inner.set_output_volume(percent).map_err(Into::into)
    }
    /// Enables or disables microphone echo cancellation.
    ///
    /// # Errors
    /// Returns the SDK lifecycle or native-media refusal for this exact attempt.
    pub fn set_echo_cancellation(&self, on: bool) -> Result<(), FfiCallError> {
        self.inner.set_echo_cancellation(on).map_err(Into::into)
    }
    /// Enables or disables microphone noise suppression.
    ///
    /// # Errors
    /// Returns the SDK lifecycle or native-media refusal for this exact attempt.
    pub fn set_noise_suppression(&self, on: bool) -> Result<(), FfiCallError> {
        self.inner.set_noise_suppression(on).map_err(Into::into)
    }
    /// Chooses suppression strength without changing whether it is enabled.
    ///
    /// # Errors
    /// Returns the SDK lifecycle or native-media refusal for this exact attempt.
    pub fn set_noise_suppression_level(
        &self,
        level: FfiNoiseSuppressionLevel,
    ) -> Result<(), FfiCallError> {
        self.inner
            .set_noise_suppression_level(level.into())
            .map_err(Into::into)
    }
    /// Sets voice-activity or push-to-talk input settings.
    ///
    /// # Errors
    /// Returns invalid input for an unsupported foreign mode, or the SDK settings/lifecycle
    /// refusal.
    pub fn set_input(&self, input: FfiInputSettings) -> Result<(), FfiCallError> {
        self.inner
            .set_input(input.try_into().map_err(|_| FfiCallError::InvalidInput)?)
            .map_err(Into::into)
    }
    /// Holds one client-numbered input source; repeat presses do not add holds.
    ///
    /// # Errors
    /// Returns the SDK refusal when the attempt can no longer accept this input source.
    pub fn press_push_to_talk(&self, source: u64) -> Result<(), FfiCallError> {
        self.inner
            .press_push_to_talk(sdk::PushToTalkSource::from_raw(source))
            .map_err(Into::into)
    }
    /// Releases one held source with the configured SDK delay.
    ///
    /// # Errors
    /// Returns the SDK refusal when the attempt can no longer accept this input source.
    pub fn release_push_to_talk(&self, source: u64) -> Result<(), FfiCallError> {
        self.inner
            .release_push_to_talk(sdk::PushToTalkSource::from_raw(source))
            .map_err(Into::into)
    }
    /// Cancels a lost input source immediately, without the release delay.
    ///
    /// # Errors
    /// Returns the SDK refusal when the attempt can no longer accept this input source.
    pub fn cancel_push_to_talk(&self, source: u64) -> Result<(), FfiCallError> {
        self.inner
            .cancel_push_to_talk(sdk::PushToTalkSource::from_raw(source))
            .map_err(Into::into)
    }
    /// Notifies the existing native media owner that device availability or selection changed.
    ///
    /// # Errors
    /// Returns the SDK lifecycle or native-media refusal for this exact attempt.
    pub fn devices_changed(&self) -> Result<(), FfiCallError> {
        self.inner.devices_changed().map_err(Into::into)
    }
    /// Sets local gain/mute for one participant's independent audio source.
    ///
    /// # Errors
    /// Returns invalid input for an invalid user UUID, or the SDK gain/lifecycle refusal.
    pub fn set_playback(
        &self,
        user_id: &str,
        source: FfiAudioSource,
        gain_percent: u16,
        muted: bool,
    ) -> Result<(), FfiCallError> {
        let user = parse_uuid(user_id).map_err(|_| FfiCallError::InvalidInput)?;
        self.inner
            .set_playback(
                sdk::AudioTarget {
                    user,
                    source: source.into(),
                },
                gain_percent,
                muted,
            )
            .map_err(Into::into)
    }
    /// Sets ordered remote-video interest without changing received audio.
    ///
    /// # Errors
    /// Returns invalid input for an invalid participant UUID, or the SDK attempt refusal.
    pub fn set_video_interest(&self, targets: Vec<FfiVideoTarget>) -> Result<(), FfiCallError> {
        let targets = targets
            .into_iter()
            .map(|target| {
                Ok(sdk::VideoTarget {
                    participant: parse_uuid(&target.user_id)
                        .map_err(|_| FfiCallError::InvalidInput)?,
                    kind: target.kind.into(),
                })
            })
            .collect::<Result<_, FfiCallError>>()?;
        self.inner.set_video_interest(targets).map_err(Into::into)
    }
    /// Sets independently wanted screen audio, highest priority first.
    ///
    /// # Errors
    /// Returns invalid input for an invalid publisher UUID, or the SDK attempt refusal.
    pub fn set_screen_audio_interest(&self, publishers: Vec<String>) -> Result<(), FfiCallError> {
        let publishers = publishers
            .into_iter()
            .map(|id| parse_uuid(&id).map_err(|_| FfiCallError::InvalidInput))
            .collect::<Result<_, _>>()?;
        self.inner
            .set_screen_audio_interest(publishers)
            .map_err(Into::into)
    }
    /// Changes camera publication intent.
    ///
    /// # Errors
    /// Returns the SDK lifecycle, device or media-capability refusal.
    pub fn set_camera(&self, on: bool) -> Result<(), FfiCallError> {
        self.inner.set_camera(on).map_err(Into::into)
    }
    /// Changes the camera's facing direction.
    ///
    /// # Errors
    /// Returns the SDK lifecycle or camera-capability refusal.
    pub fn set_camera_facing(&self, facing: FfiCameraFacing) -> Result<(), FfiCallError> {
        self.inner
            .set_camera_facing(facing.into())
            .map_err(Into::into)
    }
    /// Binds a native destination to one remote stream; no frame enters Kotlin.
    ///
    /// # Errors
    /// Returns invalid input for an invalid user UUID, closed for a released destination, ended
    /// for another attempt, or the SDK bind refusal.
    pub fn bind_video(
        &self,
        user_id: &str,
        kind: FfiVideoKind,
        destination: &Arc<FfiVideoDestination>,
    ) -> Result<(), FfiCallError> {
        self.inner
            .bind_video(
                parse_uuid(user_id).map_err(|_| FfiCallError::InvalidInput)?,
                kind.into(),
                destination.destination_for(&self.inner)?,
            )
            .map_err(Into::into)
    }
    /// Detaches and revokes a remote destination.
    ///
    /// # Errors
    /// Returns invalid input for an invalid user UUID or the SDK exact-attempt refusal.
    pub fn unbind_video(&self, user_id: &str, kind: FfiVideoKind) -> Result<(), FfiCallError> {
        self.inner
            .unbind_video(
                parse_uuid(user_id).map_err(|_| FfiCallError::InvalidInput)?,
                kind.into(),
            )
            .map_err(Into::into)
    }
    /// Binds the call's native camera preview, using its existing capture.
    ///
    /// # Errors
    /// Returns closed for a released destination, ended for another attempt, or the SDK preview
    /// refusal.
    pub fn bind_local_preview(
        &self,
        destination: &Arc<FfiVideoDestination>,
    ) -> Result<(), FfiCallError> {
        self.inner
            .bind_local_preview(destination.destination_for(&self.inner)?)
            .map_err(Into::into)
    }
    /// Releases the local preview; publication may still hold the camera.
    ///
    /// # Errors
    /// Returns the SDK refusal when this attempt cannot change its preview.
    pub fn unbind_local_preview(&self) -> Result<(), FfiCallError> {
        self.inner.unbind_local_preview().map_err(Into::into)
    }
    /// Transfers one chosen platform screen into this attempt.
    ///
    /// # Errors
    /// Returns invalid input if the source was already transferred or released, or the SDK
    /// sharing refusal.
    pub fn start_screen_share(&self, source: &Arc<FfiScreenSource>) -> Result<(), FfiCallError> {
        self.inner
            .start_screen_share(source.take().map_err(|_| FfiCallError::InvalidInput)?)
            .map_err(Into::into)
    }
    /// Stops this attempt's screen share, including a source still opening.
    ///
    /// # Errors
    /// Returns the SDK lifecycle or media refusal for this exact attempt.
    pub fn stop_screen_share(&self) -> Result<(), FfiCallError> {
        self.inner.stop_screen_share().map_err(Into::into)
    }
    /// Audio focus lost by this attempt only; late callbacks cannot mute a replacement.
    ///
    /// # Errors
    /// Returns the SDK lifecycle refusal; a callback for an ended attempt cannot affect its
    /// replacement.
    pub fn audio_focus_lost(&self) -> Result<(), FfiCallError> {
        self.inner.on_audio_focus_lost().map_err(Into::into)
    }
    /// Audio focus returned; the SDK never unmutes automatically.
    ///
    /// # Errors
    /// Returns the SDK lifecycle refusal; restored focus never implicitly unmutes.
    pub fn audio_focus_regained(&self) -> Result<(), FfiCallError> {
        self.inner.on_audio_focus_regained().map_err(Into::into)
    }
    /// The platform host terminated this exact attempt.
    ///
    /// # Errors
    /// Returns the SDK refusal if this exact attempt has already ended.
    pub fn host_terminated(&self) -> Result<(), FfiCallError> {
        self.inner.on_host_terminated().map_err(Into::into)
    }
}

/// Cancellable call-state subscription, independent of the continuing call's lifetime.
#[derive(uniffi::Object)]
pub struct FfiCallSubscription {
    inner: Watch<sdk::CallSnapshot>,
}

#[uniffi::export]
impl FfiCallSubscription {
    /// Returns the initial snapshot and then changed SDK facts; None means closed.
    ///
    /// # Errors
    /// Returns busy while another pull is pending; cancellation returns no further state.
    pub async fn next(&self) -> Result<Option<FfiCallSnapshot>, FfiError> {
        Ok(self.inner.next().await?.map(Into::into))
    }
    /// Stops observation promptly, even if Kotlin's observer is stalled.
    pub fn cancel(&self) {
        self.inner.close();
    }
}

#[uniffi::export]
impl FfiSession {
    /// Joins using the SDK coordinator. Cross-account switching belongs to the client.
    ///
    /// # Errors
    /// Preserves SDK account, channel, permission, settings and media-lease refusals; invalid
    /// foreign values return invalid input.
    pub fn join_call(
        &self,
        channel_id: &str,
        settings: FfiCallSettings,
    ) -> Result<Arc<FfiCall>, FfiCallError> {
        let channel = parse_uuid(channel_id).map_err(|_| FfiCallError::InvalidInput)?;
        let settings = settings
            .try_into()
            .map_err(|_| FfiCallError::InvalidInput)?;
        self.inner
            .calls()
            .join(channel, settings)
            .map(FfiCall::from_sdk)
            .map_err(Into::into)
    }
    /// Reattaches to this exact session's active attempt, never a replacement session.
    #[must_use]
    pub fn active_call(&self) -> Option<Arc<FfiCall>> {
        self.inner.calls().active().map(FfiCall::from_sdk)
    }
}
