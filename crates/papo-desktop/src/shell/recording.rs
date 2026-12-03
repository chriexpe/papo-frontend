//! Recording a voice message from the composer (the recorder Christian approved on 2026-12-03,
//! `docs/design.md` §3 Composer): 🎙 starts it in the shown conversation, ■ stops it into that
//! conversation's tray as an audio tile, ✕ or Escape discards it. The SDK owns the recording
//! (`OutgoingService::record_voice`): its microphone, its file and its fences. This module owns
//! the shell's side: which conversation a recording belongs to, what the composer shows of it,
//! where its result lands and what the notice says.
//!
//! A recording belongs to the conversation it started in, by its key. Leaving that conversation
//! (another channel, server or account) or opening Settings stops it and keeps it there; it
//! lands in that conversation's tray, never the one shown, and the notice says where it went.
//! Every answer carries the number of the start it answers, so one for an older recording is
//! dropped (a handle that arrives too late is cancelled). Quitting drops the handle with the
//! SDK, which discards the recording; a closed account's recording is discarded by the SDK.

use papo_sdk::{
    DiscardReason, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS_PER_MESSAGE, MAX_MESSAGE_ATTACHMENT_BYTES,
    RecorderSettings, RecordingError, RecordingState, VoiceRecording, VoiceRecordingRequest,
};
use rune::{Key, KeyEvent, Tx};

use super::Shell;
use super::recording_results::{Landed, failure_words, refusal_words};
use crate::attaching::Refused;
use crate::composer::attached::Closed;
use crate::composer::recorder_view::{RecorderLook, RecorderShown};
use crate::composer::squircles::RECORD_KEY;
use crate::composer::tray::TileSource;
use crate::notice::Refusal;
use crate::strings;
use crate::timeline::TimelineKey;

/// The shell's recording, while one runs.
#[derive(Default)]
pub(crate) struct Recorder {
    /// How many recordings were asked for in this run: each one's number.
    started: u64,
    current: Option<Current>,
}

/// The recording under way.
struct Current {
    number: u64,
    key: TimelineKey,
    /// The conversation's name when it started, for the notice if it lands elsewhere.
    place: String,
    /// The bytes it may take, for the notice if it reaches them.
    budget_bytes: u64,
    handle: Handle,
    shown: RecorderShown,
}

/// Where the SDK's side of a recording stands.
enum Handle {
    /// Asked for, not answered yet; `stop_wanted` once it was stopped meanwhile, so the handle
    /// is stopped as it comes.
    Asked { stop_wanted: bool },
    /// Running; dropping the handle discards the recording.
    Running(VoiceRecording),
}

/// The SDK's answer to a start.
enum Answer {
    Started(VoiceRecording),
    Refused(RecordingError),
    /// The account closed before it could start.
    Closed,
}

impl Shell {
    /// 🎙: records a voice message for the shown conversation. ■ (the same button while it
    /// records): stops it, keeping what was recorded.
    pub(crate) fn record_pressed(&mut self, tx: &mut Tx) {
        // A press outside the picker closes it (§16.1); this one skips `worked_outside`.
        self.drop_emoji_picker();
        if let Some(current) = self.recorder.current.as_mut() {
            stop(current);
            return;
        }
        let key = match self.attach_target() {
            Ok(key) => key,
            Err(Closed::Editing) => return self.refuse(Refusal::FinishEdit, tx),
            Err(Closed::NoDraft) => return,
        };
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        if self.call.active().is_some() {
            return self.refuse(Refusal::Recording(strings::record_in_call().into()), tx);
        }
        let (held, held_bytes) = self.composer.tray_load(key);
        if held >= MAX_ATTACHMENTS_PER_MESSAGE {
            return self.refuse(Refusal::Attach(Refused::TooMany), tx);
        }
        let budget_bytes = MAX_MESSAGE_ATTACHMENT_BYTES
            .saturating_sub(held_bytes)
            .min(MAX_ATTACHMENT_BYTES);
        self.recorder.started += 1;
        let number = self.recorder.started;
        self.recorder.current = Some(Current {
            number,
            key,
            place: self.title().name(),
            budget_bytes,
            handle: Handle::Asked { stop_wanted: false },
            shown: RecorderShown::Opening,
        });
        let voice = self.voice_settings();
        let request = VoiceRecordingRequest {
            started_local: chrono::Local::now().naive_local(),
            max_bytes: budget_bytes,
            settings: RecorderSettings {
                input_volume_percent: voice.input_percent,
                noise_suppression: voice.processing().noise_suppression,
            },
        };
        ask_to_record(&sdk, number, key, request);
        tx.focus(RECORD_KEY, true);
    }

    /// ✕ on the recorder, or Escape: discards the recording and gives the field back.
    pub(crate) fn record_cancelled(&mut self, tx: &mut Tx) {
        if let Some(Current {
            handle: Handle::Running(recording),
            ..
        }) = self.recorder.current.take()
        {
            recording.cancel();
        }
        tx.focus(crate::composer::COMPOSER_KEY, true);
    }

    /// A key on the recorder or ■: Escape discards.
    pub(crate) fn recorder_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if key.key == Key::Escape && !key.mods.shift {
            self.record_cancelled(tx);
            return true;
        }
        false
    }

    /// The view left the recording's conversation, or Settings opened over it: it stops and
    /// is kept in its own conversation.
    pub(super) fn recording_follows_view(&mut self) {
        let shown = self.composer.shown().map(|(key, _)| key);
        let settings_open = self.settings.is_some();
        if let Some(current) = self.recorder.current.as_mut()
            && (settings_open || shown != Some(current.key))
        {
            stop(current);
        }
    }

    /// Whether `key`'s conversation is recording: its edits wait, and its tray keeps room for
    /// the recording.
    pub(super) fn records_in(&self, key: TimelineKey) -> bool {
        self.recorder
            .current
            .as_ref()
            .is_some_and(|current| current.key == key)
    }

    /// What `key`'s tray holds, counting a recording under way there as one more file, so files
    /// attached meanwhile never leave it without room.
    pub(super) fn tray_load_with_recording(&self, key: TimelineKey) -> (usize, u64) {
        let (held, held_bytes) = self.composer.tray_load(key);
        (held + usize::from(self.records_in(key)), held_bytes)
    }

    /// What the composer draws of recording for the shown conversation.
    pub(super) fn recorder_look(&self, bars_pt: Option<f32>) -> RecorderLook<'_> {
        let shown = self.composer.shown();
        if let Some(current) = &self.recorder.current
            && shown.is_some_and(|(key, _)| key == current.key)
        {
            return RecorderLook::Active {
                shown: &current.shown,
                bars_pt,
            };
        }
        let editing = shown.is_some_and(|(_, draft)| draft.mode.editing().is_some());
        if editing || self.call.active().is_some() {
            RecorderLook::Hidden
        } else {
            RecorderLook::Ready
        }
    }

    /// The SDK answered start `number`.
    fn recording_answered(&mut self, number: u64, answer: Answer, tx: &mut Tx) -> bool {
        let Some(current) = self
            .recorder
            .current
            .as_mut()
            .filter(|current| current.number == number)
        else {
            // Cancelled meanwhile, or another started: this one is not wanted.
            if let Answer::Started(recording) = answer {
                recording.cancel();
            }
            return false;
        };
        match answer {
            Answer::Started(recording) => {
                if matches!(current.handle, Handle::Asked { stop_wanted: true }) {
                    recording.stop();
                }
                current.handle = Handle::Running(recording);
                false
            }
            Answer::Refused(RecordingError::NoRoom) => {
                self.recorder.current = None;
                self.refuse(Refusal::Attach(Refused::TooMuchTogether), tx);
                true
            }
            Answer::Refused(error) => {
                self.recorder.current = None;
                if let Some(words) = refusal_words(&error) {
                    self.refuse(Refusal::Recording(words.into()), tx);
                }
                true
            }
            Answer::Closed => {
                self.recorder.current = None;
                true
            }
        }
    }

    /// Recording `number` moved on: what it shows, or how it ended.
    fn recording_moved(&mut self, number: u64, state: RecordingState, tx: &mut Tx) -> bool {
        let ours = |current: &Current| current.number == number;
        if !self.recorder.current.as_ref().is_some_and(ours) {
            return false;
        }
        let shown = match state {
            RecordingState::Starting => return false,
            RecordingState::Recording { elapsed_ms, levels } => {
                RecorderShown::Recording { elapsed_ms, levels }
            }
            RecordingState::Finishing { elapsed_ms } => RecorderShown::Finishing { elapsed_ms },
            RecordingState::Completed(done) => {
                if let Some(current) = self.recorder.current.take() {
                    let landed = Landed {
                        name: done.name,
                        size_bytes: done.staged.size_bytes(),
                        source: TileSource::Staged(done.staged),
                        ended: done.ended,
                    };
                    let (key, budget_bytes) = (current.key, current.budget_bytes);
                    self.recording_landed(key, &current.place, budget_bytes, landed, tx);
                }
                return true;
            }
            RecordingState::Discarded(reason) => {
                self.recorder.current = None;
                if reason == DiscardReason::Empty {
                    self.refuse(Refusal::Recording(strings::record_empty().into()), tx);
                }
                return true;
            }
            RecordingState::Failed(failure) => {
                self.recorder.current = None;
                self.refuse(Refusal::Recording(failure_words(failure).into()), tx);
                return true;
            }
        };
        let Some(current) = self.recorder.current.as_mut() else {
            return false;
        };
        let changed = current.shown != shown;
        current.shown = shown;
        changed
    }
}

/// Asks the SDK to record `request` for `key`, and follows the recording's states.
fn ask_to_record(
    sdk: &crate::sdk_bridge::Sdk<Shell>,
    number: u64,
    key: TimelineKey,
    request: VoiceRecordingRequest,
) {
    let updates = sdk.updates();
    sdk.run(move |client| async move {
        let answer = match client.session(key.account) {
            Ok(session) => match session.outgoing().record_voice(key.channel, request) {
                Ok(recording) => Answer::Started(recording),
                Err(error) => Answer::Refused(error),
            },
            Err(_) => Answer::Closed,
        };
        let mut states = match &answer {
            Answer::Started(recording) => Some(recording.subscribe()),
            Answer::Refused(_) | Answer::Closed => None,
        };
        updates.send_tx(move |shell, tx| shell.recording_answered(number, answer, tx));
        // Every state, until the last; the receiver holds no handle, so the shell's alone
        // keeps the recording.
        while let Some(receiver) = states.as_mut() {
            let state = receiver.borrow_and_update().clone();
            let over = state.is_over();
            updates.send_tx(move |shell, tx| shell.recording_moved(number, state, tx));
            if over || receiver.changed().await.is_err() {
                break;
            }
        }
    });
}

/// Stops `current`, keeping what it recorded; before the SDK answered, as soon as it does.
fn stop(current: &mut Current) {
    if !current.shown.stoppable() {
        return;
    }
    match &mut current.handle {
        Handle::Running(recording) => recording.stop(),
        Handle::Asked { stop_wanted } => *stop_wanted = true,
    }
}

#[cfg(test)]
impl Shell {
    /// Starts a recording in `key` as if the SDK had answered, showing `shown`.
    pub(crate) fn recording_for_test(&mut self, key: TimelineKey, shown: RecorderShown) {
        self.recorder.started += 1;
        self.recorder.current = Some(Current {
            number: self.recorder.started,
            key,
            place: self.title().name(),
            budget_bytes: MAX_ATTACHMENT_BYTES,
            handle: Handle::Asked { stop_wanted: false },
            shown,
        });
    }

    /// Whether a stop is waiting for the SDK's answer.
    pub(crate) fn recording_stop_wanted(&self) -> Option<bool> {
        self.recorder
            .current
            .as_ref()
            .map(|current| matches!(current.handle, Handle::Asked { stop_wanted: true }))
    }
}
