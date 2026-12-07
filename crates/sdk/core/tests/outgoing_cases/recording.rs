//! Recording a voice message with a scripted recorder: kept, discarded and failed endings, the
//! one-at-a-time slot, the budget, a closing account, and the result staged, kept in a draft
//! across a relaunch, sent, and collected when nothing keeps it. Calls are `recording_calls.rs`.

use super::*;
use papo_sdk::{
    DiscardReason, FakeMediaFactory, FakeRecording, FakeVoiceRecorder, RecorderEnd,
    RecorderFailure, RecorderRefusal, RecorderSettings, RecordingEnd, RecordingError,
    RecordingFailure, RecordingState, VoiceRecording, VoiceRecordingRequest,
};
use std::{io::Read, sync::Arc, time::Duration};

pub(super) const OGG: &[u8] = b"OggS one page of Opus";

pub(super) fn recording_fixture() -> Result<(Fixture, FakeVoiceRecorder)> {
    let mut f = Fixture::new(Config::default())?;
    let recorder = FakeVoiceRecorder::default();
    f.config.voice_recorder = Some(Arc::new(recorder.clone()));
    f.config.media_engine = Some(Arc::new(FakeMediaFactory::new()));
    f.reopen()?;
    Ok((f, recorder))
}

pub(super) fn request(max_bytes: u64) -> VoiceRecordingRequest {
    VoiceRecordingRequest {
        started_local: chrono::NaiveDate::from_ymd_opt(2026, 12, 3)
            .and_then(|day| day.and_hms_opt(14, 5, 2))
            .expect("a valid time"),
        max_bytes,
        settings: RecorderSettings {
            input_volume_percent: 120,
            noise_suppression: true,
            noise_suppression_level: papo_sdk::NoiseSuppressionLevel::Low,
        },
    }
}

/// Waits for `recording` to reach a state `wanted` accepts.
pub(super) async fn until(
    recording: &VoiceRecording,
    wanted: impl Fn(&RecordingState) -> bool,
) -> Result<RecordingState> {
    let mut states = recording.subscribe();
    loop {
        let state = states.borrow_and_update().clone();
        if wanted(&state) {
            return Ok(state);
        }
        states.changed().await?;
    }
}

pub(super) async fn ended(recording: &VoiceRecording) -> Result<RecordingState> {
    until(recording, RecordingState::is_over).await
}

/// The recorder's side of `recording`, once its microphone is open.
pub(super) async fn opened(
    recording: &VoiceRecording,
    recorder: &FakeVoiceRecorder,
) -> Result<Arc<FakeRecording>> {
    until(recording, |state| {
        matches!(state, RecordingState::Recording { .. })
    })
    .await?;
    Ok(recorder.latest().ok_or("the recorder started")?)
}

/// Waits for `condition`, which the SDK makes true from its own tasks.
pub(super) async fn eventually(condition: impl Fn() -> bool) {
    while !condition() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// The names in the account's staging directory, temporary copies included.
fn staging_names(f: &Fixture, account: papo_sdk::AccountId) -> std::io::Result<Vec<String>> {
    let directory = papo_sdk::DataRoot::new(f.profile.path()).outgoing_files(account);
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    entries
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect()
}

#[test]
fn a_stopped_recording_is_staged_whole_with_its_length_and_name() -> Result {
    let (f, recorder) = recording_fixture()?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let recording = session.outgoing().record_voice(channel, request(1 << 20))?;
        assert_eq!(recording.channel(), channel);
        assert_eq!(recording.account(), session.account());
        let fake = opened(&recording, &recorder).await?;
        assert_eq!(fake.settings.input_volume_percent, 120);
        assert!(fake.settings.noise_suppression);

        assert!(fake.write(&OGG[..4]));
        fake.progress(400, Some(-30));
        fake.progress(800, None);
        let shown = until(&recording, |state| {
            matches!(
                state,
                RecordingState::Recording {
                    elapsed_ms: 800,
                    ..
                }
            )
        })
        .await?;
        let RecordingState::Recording { levels, .. } = shown else {
            unreachable!()
        };
        assert_eq!(
            &*levels,
            &[-30, -127],
            "oldest first; nothing measured is silence"
        );

        recording.stop();
        until(&recording, |state| {
            matches!(state, RecordingState::Finishing { elapsed_ms: 800 })
        })
        .await?;
        assert!(fake.stop_asked());
        assert!(
            fake.write(&OGG[4..]),
            "the last bytes still land after Stop"
        );
        fake.finish(1_250, RecorderEnd::Stopped);

        let RecordingState::Completed(done) = ended(&recording).await? else {
            return Err("kept".into());
        };
        assert_eq!(done.name, "audio_20261203_140502.ogg");
        assert_eq!(done.duration_ms, 1_250);
        assert_eq!(done.ended, RecordingEnd::Stopped);
        assert_eq!(done.staged.account(), session.account());
        let mut bytes = Vec::new();
        session
            .outgoing()
            .open_staged(&done.staged)
            .await?
            .read_to_end(&mut bytes)?;
        assert_eq!(bytes, OGG);
        assert!(fake.dropped(), "the microphone closed");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn cancelling_or_dropping_every_handle_keeps_nothing_and_frees_the_microphone() -> Result {
    let (f, recorder) = recording_fixture()?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let account = session.account();
        let queue = session.outgoing();

        let recording = queue.record_voice(channel, request(1 << 20))?;
        let fake = opened(&recording, &recorder).await?;
        assert!(fake.write(OGG));
        recording.cancel();
        assert!(matches!(
            ended(&recording).await?,
            RecordingState::Discarded(DiscardReason::Cancelled)
        ));
        assert!(fake.dropped());
        assert!(!fake.write(OGG), "the recorder hears it was abandoned");
        assert_eq!(
            staging_names(&f, account)?,
            Vec::<String>::new(),
            "no copy is left"
        );

        let recording = queue.record_voice(channel, request(1 << 20))?;
        let fake = opened(&recording, &recorder).await?;
        let mut states = recording.subscribe();
        drop(recording);
        while !states.borrow_and_update().is_over() {
            states.changed().await?;
        }
        assert!(matches!(
            *states.borrow(),
            RecordingState::Discarded(DiscardReason::Cancelled)
        ));
        assert!(
            fake.dropped(),
            "the microphone closed before the ending was published"
        );
        assert_eq!(staging_names(&f, account)?, Vec::<String>::new());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn one_recording_at_a_time_and_each_ending_frees_the_slot() -> Result {
    let (f, recorder) = recording_fixture()?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        for round in 0..3_u64 {
            let recording = queue.record_voice(channel, request(1 << 20))?;
            assert!(matches!(
                queue.record_voice(channel, request(1 << 20)),
                Err(RecordingError::AlreadyRecording)
            ));
            let fake = opened(&recording, &recorder).await?;
            assert!(fake.write(OGG));
            recording.stop();
            eventually(|| fake.stop_asked()).await;
            fake.finish(1_000 + round, RecorderEnd::Stopped);
            assert!(matches!(
                ended(&recording).await?,
                RecordingState::Completed(_)
            ));
            assert!(fake.dropped());
        }
        assert_eq!(recorder.started().len(), 3);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn empty_refused_and_failed_recordings_keep_nothing() -> Result {
    let (f, recorder) = recording_fixture()?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let account = session.account();
        let queue = session.outgoing();

        let recording = queue.record_voice(channel, request(1 << 20))?;
        let fake = opened(&recording, &recorder).await?;
        assert!(fake.write(b"OggS headers only"));
        recording.stop();
        eventually(|| fake.stop_asked()).await;
        fake.finish(0, RecorderEnd::Stopped);
        assert!(matches!(
            ended(&recording).await?,
            RecordingState::Discarded(DiscardReason::Empty)
        ));

        recorder.refuse_next(RecorderRefusal::MicrophoneBusy);
        let recording = queue.record_voice(channel, request(1 << 20))?;
        assert!(matches!(
            ended(&recording).await?,
            RecordingState::Failed(RecordingFailure::MicrophoneBusy)
        ));

        let recording = queue.record_voice(channel, request(1 << 20))?;
        let fake = opened(&recording, &recorder).await?;
        assert!(fake.write(OGG));
        fake.fail(RecorderFailure::DeviceFailed);
        assert!(matches!(
            ended(&recording).await?,
            RecordingState::Failed(RecordingFailure::DeviceFailed)
        ));
        assert!(fake.dropped());
        assert_eq!(staging_names(&f, account)?, Vec::<String>::new());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn the_budget_ends_a_recording_kept_and_too_little_room_refuses_one() -> Result {
    let (f, recorder) = recording_fixture()?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        assert!(matches!(
            queue.record_voice(channel, request(64 * 1024)),
            Err(RecordingError::NoRoom)
        ));

        let budget = 256 * 1024;
        let recording = queue.record_voice(channel, request(budget))?;
        let fake = opened(&recording, &recorder).await?;
        // Up to the margin kept for the last bytes: the SDK asks the recorder to stop.
        let page = vec![9_u8; 16 * 1024];
        for _ in 0..(budget - 64 * 1024) / 16_384 {
            assert!(fake.write(&page));
        }
        eventually(|| fake.stop_asked()).await;
        assert!(fake.write(b"the last page"));
        fake.finish(60_000, RecorderEnd::Stopped);
        let RecordingState::Completed(done) = ended(&recording).await? else {
            return Err("kept at the limit".into());
        };
        assert_eq!(done.ended, RecordingEnd::LimitReached);
        assert!(done.staged.size_bytes() <= budget);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn removing_the_account_discards_its_recording() -> Result {
    let (f, recorder) = recording_fixture()?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let recording = session.outgoing().record_voice(channel, request(1 << 20))?;
        let fake = opened(&recording, &recorder).await?;
        assert!(fake.write(OGG));
        f.client()
            .handle()
            .remove_account(session.account())
            .await?;
        assert!(matches!(
            ended(&recording).await?,
            RecordingState::Discarded(DiscardReason::Closed)
        ));
        assert!(fake.dropped());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_client_without_a_recorder_says_so() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        assert!(matches!(
            session.outgoing().record_voice(channel, request(1 << 20)),
            Err(RecordingError::Unavailable)
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_kept_recording_survives_a_relaunch_in_its_draft_and_sends_as_audio() -> Result {
    let (mut f, recorder) = recording_fixture()?;
    let (account, channel) = f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();

        // A recording nothing keeps is collected.
        let unkept = queue.record_voice(channel, request(1 << 20))?;
        let fake = opened(&unkept, &recorder).await?;
        assert!(fake.write(b"OggS never kept"));
        unkept.stop();
        eventually(|| fake.stop_asked()).await;
        fake.finish(500, RecorderEnd::Stopped);
        assert!(matches!(
            ended(&unkept).await?,
            RecordingState::Completed(_)
        ));
        drop(unkept);

        let recording = queue.record_voice(channel, request(1 << 20))?;
        let fake = opened(&recording, &recorder).await?;
        assert!(fake.write(OGG));
        recording.stop();
        eventually(|| fake.stop_asked()).await;
        fake.finish(1_500, RecorderEnd::Stopped);
        let RecordingState::Completed(done) = ended(&recording).await? else {
            return Err("kept".into());
        };
        let body = DraftBody {
            message: OutgoingMessage {
                content: "ouve isso".into(),
                attachments: vec![OutgoingAttachment::from_staged(done.name, done.staged)],
                ..Default::default()
            },
            mentions: Vec::new(),
        };
        queue.save_draft(channel, body, UnixMicros(1), None).await?;
        Ok::<_, Box<dyn std::error::Error>>((session.account(), channel))
    })??;
    f.reopen()?;
    f.run(async {
        let session = f.client().handle().session(account)?;
        let queue = session.outgoing();
        let draft = queue.draft(channel).await?.ok_or("the draft survived")?;
        let attachment = &draft.body.message.attachments[0];
        assert_eq!(attachment.filename, "audio_20261203_140502.ogg");
        let staged = attachment.staged().ok_or("staged")?;
        let names = staging_names(&f, account)?;
        assert_eq!(
            names,
            [staged.digest_hex()],
            "the unkept recording was collected"
        );

        queue
            .enqueue(
                channel,
                id(40),
                OperationKind::Message(draft.body.message.clone()),
                UnixMicros(2),
            )
            .await?;
        let sent = state(&session, id(40), OperationState::Sent).await?;
        let message = sent.message.as_ref().ok_or("the server's message")?;
        let uploaded = &message.attachments.as_ref().ok_or("attachments")?[0];
        assert_eq!(
            uploaded.original_file_name.as_deref(),
            Some("audio_20261203_140502.ogg")
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
