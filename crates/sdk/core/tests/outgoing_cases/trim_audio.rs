//! Trimming audio over loopback: a preparation started at Save writes the cut once, a message
//! takes it (also while it still runs) and sends exactly those bytes, an enqueue without a
//! preparation writes the same bytes, and a preparation for other bytes is never taken.

use super::*;
use papo_sdk::{
    Anonymize, AttachmentEdit, AttachmentInspection, AvError, MediaInfo, OperationFailure,
    StagedAttachment, StagingFailure, TrimRange, UnsupportedMedia,
};

const SECRET: &[u8] = b"GPS-SECRET-48.8584N";

fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/av_containers/testdata")
        .join(name);
    std::fs::read(path).unwrap()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn trim(start_us: u64, end_us: u64, anonymize: Anonymize) -> AttachmentEdit {
    AttachmentEdit {
        anonymize,
        trim: Some(TrimRange { start_us, end_us }),
        ..AttachmentEdit::default()
    }
}

fn message_with(attachment: OutgoingAttachment) -> OperationKind {
    OperationKind::Message(OutgoingMessage {
        attachments: vec![attachment],
        ..Default::default()
    })
}

async fn media(
    queue: &papo_sdk::OutgoingService,
    staged: &StagedAttachment,
) -> std::result::Result<MediaInfo, Box<dyn std::error::Error>> {
    match queue.inspect_attachment(staged).await? {
        AttachmentInspection::Media(info) => Ok(info),
        other => Err(format!("not media: {other:?}").into()),
    }
}

#[test]
fn a_prepared_trim_is_sent_once_at_its_kept_length() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("opus-tagged.ogg")))
            .await?;
        let grid = media(&queue, &original)
            .await?
            .trimming
            .ok_or("not trimmable")?;
        let edit = trim(100_000, 300_000, Anonymize::Off);
        let wanted = grid.snap(edit.trim.ok_or("no trim")?).ok_or("empty")?;
        let prepared = queue.prepare_attachment(original.clone(), edit)?;
        let ready = prepared
            .ready()
            .await
            .map_err(|failure| format!("{failure:?}"))?;
        let kept = media(&queue, &ready)
            .await?
            .trimming
            .ok_or("not trimmable")?;
        assert_eq!(kept.duration_us(), wanted.end_us - wanted.start_us);
        let attachment =
            OutgoingAttachment::from_prepared("memo.ogg", &prepared, edit).ok_or("stale")?;
        queue
            .enqueue(channel, id(1), message_with(attachment), UnixMicros(0))
            .await?;
        state(&session, id(1), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        assert_eq!(upload.files[0].filename, "memo.ogg");
        // The prepared bytes, not a second cut of them.
        assert_eq!(upload.files[0].sha256, *ready.digest());
        let body = f.server().take_message_body().await.ok_or("no body")?;
        assert!(contains(&body, SECRET), "a trim alone keeps the metadata");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_trim_sent_while_it_prepares_goes_anonymized_once_ready() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("opus-tagged.ogg")))
            .await?;
        let edit = trim(40_000, 400_000, Anonymize::WhereSupported);
        let prepared = queue.prepare_attachment(original, edit)?;
        let attachment =
            OutgoingAttachment::from_prepared("memo.ogg", &prepared, edit).ok_or("stale")?;
        // The tile's handle goes with Send; the message keeps the preparation alive.
        drop(prepared);
        queue
            .enqueue(channel, id(1), message_with(attachment), UnixMicros(0))
            .await?;
        state(&session, id(1), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        let (stem, extension) = upload.files[0]
            .filename
            .split_once('.')
            .ok_or("no extension")?;
        assert_eq!((stem.len(), extension), (papo_sdk::NAME_LENGTH, "ogg"));
        let body = f.server().take_message_body().await.ok_or("no body")?;
        assert!(!contains(&body, SECRET) && !contains(&body, b"Lavf"));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_trim_applied_at_send_writes_what_a_preparation_writes() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        for (local, name) in [(1_u8, "tagged.wav"), (2, "trim.flac")] {
            let original = queue
                .stage_attachment(std::io::Cursor::new(fixture(name)))
                .await?;
            let edit = trim(20_000, 90_000, Anonymize::Required);
            let prepared = queue.prepare_attachment(original.clone(), edit)?;
            let ready = prepared
                .ready()
                .await
                .map_err(|failure| format!("{failure:?}"))?;
            queue
                .enqueue(
                    channel,
                    id(local.into()),
                    message_with(OutgoingAttachment::from_staged(name, original).with_edit(edit)),
                    UnixMicros(local.into()),
                )
                .await?;
            state(&session, id(local.into()), OperationState::Sent).await?;
            let upload = f.server().take_received_upload().await.ok_or("no upload")?;
            assert_eq!(upload.files[0].sha256, *ready.digest(), "{name}");
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_preparation_for_other_bytes_is_not_taken() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.wav")))
            .await?;
        let other = queue
            .stage_attachment(std::io::Cursor::new(fixture("trim.flac")))
            .await?;
        let edit = trim(0, 50_000, Anonymize::Off);
        let prepared = queue.prepare_attachment(original.clone(), edit)?;
        assert!(prepared.is_for(&original, &edit));
        // The name may change after Save; the bytes may not.
        let renamed = AttachmentEdit {
            random_name: true,
            ..edit
        };
        assert!(prepared.is_for(&original, &renamed));
        assert!(OutgoingAttachment::from_prepared("a.wav", &prepared, renamed).is_some());
        for stale in [
            trim(0, 60_000, Anonymize::Off),
            trim(0, 50_000, Anonymize::Required),
        ] {
            assert!(!prepared.is_for(&original, &stale));
            assert!(OutgoingAttachment::from_prepared("a.wav", &prepared, stale).is_none());
        }
        assert!(!prepared.is_for(&other, &edit));
        // Watching it does not keep it alive: the last handle gone, it ends.
        let ended = prepared.ended();
        drop(prepared);
        tokio::time::timeout(std::time::Duration::from_secs(5), ended).await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_file_without_a_grid_refuses_a_trim() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let mp3 = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp3")))
            .await?;
        assert_eq!(media(&queue, &mp3).await?.trimming, None);
        let edit = trim(0, 50_000, Anonymize::Off);
        let prepared = queue.prepare_attachment(mp3.clone(), edit)?;
        assert_eq!(prepared.ready().await, Err(StagingFailure::Refused));
        let refused = queue
            .enqueue(
                channel,
                id(1),
                message_with(
                    OutgoingAttachment::from_staged("song.mp3", mp3.clone()).with_edit(edit),
                ),
                UnixMicros(0),
            )
            .await;
        assert!(matches!(
            refused,
            Err(OutgoingError::Media(AvError::Unsupported(
                UnsupportedMedia::Trim
            )))
        ));
        // Only a trim is prepared ahead.
        assert!(matches!(
            queue.prepare_attachment(mp3, AttachmentEdit::default()),
            Err(OutgoingError::InvalidInput)
        ));
        assert!(f.server().take_received_upload().await.is_none());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_edit_changed_after_its_preparation_is_refused_never_skipped() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("opus-tagged.ogg")))
            .await?;
        let edit = trim(100_000, 300_000, Anonymize::Off);
        let prepared = queue.prepare_attachment(original, edit)?;
        for (local, changed) in [
            (1_u8, trim(100_000, 300_000, Anonymize::Required)),
            (2, trim(0, 450_000, Anonymize::Off)),
            (3, AttachmentEdit::default()),
        ] {
            let attachment = OutgoingAttachment::from_prepared("memo.ogg", &prepared, edit)
                .ok_or("stale")?
                .with_edit(changed);
            let refused = queue
                .enqueue(
                    channel,
                    id(local.into()),
                    message_with(attachment),
                    UnixMicros(0),
                )
                .await;
            // A message holding a preparation waits as Preparing; it fails once it is ready.
            if refused.is_ok() {
                let failed = state(&session, id(local.into()), OperationState::Failed).await?;
                assert_eq!(failed.failure, Some(OperationFailure::AttachmentRefused));
            }
        }
        assert!(f.server().take_received_upload().await.is_none());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_live_recording_from_the_recorder_is_trimmed_and_sent() -> Result {
    // Made by the voice recorder's own graph (papo-call's recorder test) from a microphone that
    // starts 0.2 s late and delivers in held-back bursts: a positive origin and wandering
    // granules, nothing lost.
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("recorder-live.ogg")))
            .await?;
        let grid = media(&queue, &original)
            .await?
            .trimming
            .ok_or("a live recording must be trimmable")?;
        assert!(
            grid.start_us() > 150_000,
            "its first sample shows after 0.2 s: {grid:?}"
        );
        let edit = trim(300_000, 1_200_000, Anonymize::Required);
        let wanted = grid.snap(edit.trim.ok_or("no trim")?).ok_or("empty")?;
        let prepared = queue.prepare_attachment(original, edit)?;
        let ready = prepared
            .ready()
            .await
            .map_err(|failure| format!("{failure:?}"))?;
        let kept = media(&queue, &ready)
            .await?
            .trimming
            .ok_or("cut not trimmable")?;
        assert!(kept.duration_us().abs_diff(wanted.end_us - wanted.start_us) <= 1);
        assert_eq!(kept.start_us(), 0, "a cut starts its own timeline at zero");
        let attachment =
            OutgoingAttachment::from_prepared("audio_20261204_001500.ogg", &prepared, edit)
                .ok_or("stale")?;
        queue
            .enqueue(channel, id(1), message_with(attachment), UnixMicros(0))
            .await?;
        state(&session, id(1), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        assert_eq!(upload.files[0].sha256, *ready.digest());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
