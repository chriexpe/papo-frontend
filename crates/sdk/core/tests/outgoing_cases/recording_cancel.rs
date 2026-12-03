//! A voice recording cancelled, or its account closed, while it finishes: after its stream was
//! staged and while its microphone is released, nothing is published as kept afterwards.

use super::recording::{OGG, ended, eventually, opened, recording_fixture, request};
use super::*;
use papo_sdk::{DiscardReason, RecorderEnd, RecordingState};

#[test]
fn a_cancel_while_the_microphone_is_released_keeps_nothing() -> Result {
    let (f, recorder) = recording_fixture()?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let recording = session.outgoing().record_voice(channel, request(1 << 20))?;
        let fake = opened(&recording, &recorder).await?;
        let release = fake.hold_release();
        assert!(fake.write(OGG));
        recording.stop();
        eventually(|| fake.stop_asked()).await;
        fake.finish(1_000, RecorderEnd::Stopped);
        // Staged, and now waiting on the microphone to close.
        eventually(|| fake.releasing()).await;
        recording.cancel();
        release.open();
        assert!(matches!(
            ended(&recording).await?,
            RecordingState::Discarded(DiscardReason::Cancelled)
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_account_closed_while_the_microphone_is_released_keeps_nothing() -> Result {
    let (f, recorder) = recording_fixture()?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let recording = session.outgoing().record_voice(channel, request(1 << 20))?;
        let fake = opened(&recording, &recorder).await?;
        let release = fake.hold_release();
        assert!(fake.write(OGG));
        recording.stop();
        eventually(|| fake.stop_asked()).await;
        fake.finish(1_000, RecorderEnd::Stopped);
        eventually(|| fake.releasing()).await;
        let handle = f.client().handle();
        let removal = handle.remove_account(session.account());
        let (removed, ending) = tokio::join!(removal, async {
            // The removal closes the session first, then waits for the recording's task.
            eventually(|| session.is_closed()).await;
            release.open();
            ended(&recording).await
        });
        removed?;
        assert!(matches!(
            ending?,
            RecordingState::Discarded(DiscardReason::Closed)
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
