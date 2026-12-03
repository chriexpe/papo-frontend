//! A voice recording beside calls, with a scripted recorder: a call holds the microphone, takes
//! it from a recording, and does so too when it starts while the recorder is still opening.

use super::recording::{OGG, ended, eventually, opened, recording_fixture, request};
use super::*;
use papo_sdk::{CallSettings, RecorderEnd, RecordingEnd, RecordingError, RecordingState};

/// `session`'s voice channel "voz", once its resources list it.
async fn voice_channel(f: &Fixture, session: &Session) -> Result<Uuid> {
    let voice: Uuid = f
        .server()
        .create_voice_channel("voz")
        .await?
        .id
        .ok_or("voice channel")?
        .parse()?;
    let mut resources = session.subscribe_resources();
    while resources.borrow().channels.get(voice).is_none() {
        resources.changed().await?;
    }
    Ok(voice)
}

#[test]
fn a_call_holds_the_microphone_and_takes_it_from_a_recording() -> Result {
    let (f, recorder) = recording_fixture()?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let voice = voice_channel(&f, &session).await?;
        let queue = session.outgoing();
        let recording = queue.record_voice(channel, request(1 << 20))?;
        let fake = opened(&recording, &recorder).await?;
        assert!(fake.write(OGG));

        let call = session.calls().join(voice, CallSettings::default())?;
        eventually(|| fake.stop_asked()).await;
        fake.finish(2_000, RecorderEnd::Stopped);
        let RecordingState::Completed(done) = ended(&recording).await? else {
            return Err("kept when the call took the microphone".into());
        };
        assert_eq!(done.ended, RecordingEnd::MicrophoneTaken);

        assert!(matches!(
            queue.record_voice(channel, request(1 << 20)),
            Err(RecordingError::InCall)
        ));
        drop(call);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_call_that_starts_while_the_microphone_opens_still_takes_it() -> Result {
    let (f, recorder) = recording_fixture()?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let voice = voice_channel(&f, &session).await?;
        let gate = recorder.hold_next_start();
        let recording = session.outgoing().record_voice(channel, request(1 << 20))?;
        let call = session.calls().join(voice, CallSettings::default())?;
        eventually(|| f.client().handle().active_call().is_some()).await;
        gate.open();
        // Asked to stop as soon as it opened, so it may never be seen recording.
        eventually(|| recorder.latest().is_some()).await;
        let fake = recorder.latest().ok_or("the recorder started")?;
        eventually(|| fake.stop_asked()).await;
        assert!(fake.write(OGG));
        fake.finish(300, RecorderEnd::Stopped);
        let RecordingState::Completed(done) = ended(&recording).await? else {
            return Err("kept".into());
        };
        assert_eq!(done.ended, RecordingEnd::MicrophoneTaken);
        drop(call);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
