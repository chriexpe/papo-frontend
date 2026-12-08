//! Exporting video over loopback with a scripted exporter: a lossless trim cut on its keyframe,
//! a size re-encoded into MP4 and renamed, one correction of an encode over its ceiling and the
//! typed refusal when nothing fits, consent for a lower resolution, the message that waits as
//! Preparing, the export stopped with its last handle, and an export edit never run inline.

use super::*;
use papo_sdk::{
    Anonymize, AttachmentEdit, AudioCoding, AudioFacts, ExportCapabilities, ExportError,
    ExportFailure, ExportKind, ExportRefusal, FakeMediaExporter, MediaFacts, ProbedContainer,
    SizeChoice, StagingFailure, TrimRange, VideoCoding, VideoFacts, VideoRate,
};
use std::sync::Arc;

pub(super) const SECRET: &[u8] = b"GPS-SECRET-48.8584N";

pub(super) fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/av_containers/testdata")
        .join(name);
    std::fs::read(path).unwrap()
}

pub(super) fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

pub(super) fn exporting(capabilities: ExportCapabilities) -> Result<(Fixture, FakeMediaExporter)> {
    let mut f = Fixture::new(Config::default())?;
    let exporter = FakeMediaExporter::new(capabilities);
    f.config.media_exporter = Some(Arc::new(exporter.clone()));
    f.reopen()?;
    Ok((f, exporter))
}

pub(super) fn both() -> ExportCapabilities {
    ExportCapabilities::new(true, true)
}

/// A 64 × 48 H.264 video with AAC, keyframes every 200 ms, as the fixtures are.
pub(super) fn video(duration_us: u64, size_bytes: u64) -> MediaFacts {
    let mut facts = MediaFacts::new(ProbedContainer::Mp4, duration_us, size_bytes);
    facts.video = Some(VideoFacts::new(VideoCoding::H264, 64, 48));
    facts.audio = vec![AudioFacts::new(AudioCoding::Aac, 1, 8000)];
    facts.keyframes_us = (0..=(duration_us / 200_000))
        .map(|index| index * 200_000)
        .collect();
    facts
}

pub(super) fn message_with(attachment: OutgoingAttachment) -> OperationKind {
    OperationKind::Message(OutgoingMessage {
        attachments: vec![attachment],
        ..Default::default()
    })
}

fn fit(max_bytes: u64) -> AttachmentEdit {
    AttachmentEdit {
        size: SizeChoice::FitTo { max_bytes },
        ..AttachmentEdit::default()
    }
}

#[test]
fn a_lossless_video_trim_is_cut_on_its_keyframe_and_sent_once() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(2_000_000, original.size_bytes()));
        exporter.then_write(fixture("tagged.mp4"));
        let edit = AttachmentEdit {
            trim: Some(TrimRange {
                start_us: 450_000,
                end_us: 1_300_000,
            }),
            ..AttachmentEdit::default()
        };
        let prepared = queue.prepare_attachment(original.clone(), edit)?;
        let ready = prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        let jobs = exporter.jobs();
        let kept = TrimRange {
            start_us: 400_000,
            end_us: 1_300_000,
        };
        assert_eq!(jobs.len(), 1);
        assert_eq!(
            (jobs[0].range, jobs[0].kind),
            (Some(kept), ExportKind::Remux)
        );
        let report = prepared.report().ok_or("no report")?;
        assert_eq!(report.range, Some(kept));
        assert!(!report.reencoded);
        assert_eq!(prepared.progress_permille(), 1000);
        let attachment =
            OutgoingAttachment::from_prepared("clip.mp4", &prepared, edit).ok_or("stale")?;
        queue
            .enqueue(channel, id(1), message_with(attachment), UnixMicros(0))
            .await?;
        state(&session, id(1), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        assert_eq!(upload.files[0].filename, "clip.mp4");
        assert_eq!(upload.files[0].sha256, *ready.digest());
        let body = f.server().take_message_body().await.ok_or("no body")?;
        assert!(contains(&body, SECRET), "a trim alone keeps the metadata");
        assert_eq!(exporter.jobs().len(), 1, "never exported twice");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_size_is_reencoded_into_mp4_renamed_and_cleaned_when_anonymized() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mov")))
            .await?;
        // In proportion, a copy can't fit 8 000 bytes: only the encode is planned.
        exporter.probe_as(video(200_000, 1_000_000));
        exporter.then_write(fixture("tagged.mp4"));
        let edit = AttachmentEdit {
            anonymize: Anonymize::Required,
            ..fit(10_000)
        };
        let prepared = queue.prepare_attachment(original, edit)?;
        prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        let jobs = exporter.jobs();
        assert!(matches!(jobs[0].kind, ExportKind::Encode(_)), "{jobs:?}");
        assert!(prepared.report().ok_or("no report")?.reencoded);
        let attachment =
            OutgoingAttachment::from_prepared("clip.mov", &prepared, edit).ok_or("stale")?;
        queue
            .enqueue(channel, id(1), message_with(attachment), UnixMicros(0))
            .await?;
        state(&session, id(1), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        let (stem, extension) = upload.files[0]
            .filename
            .split_once('.')
            .ok_or("no extension")?;
        assert_eq!((stem.len(), extension), (papo_sdk::NAME_LENGTH, "mp4"));
        let body = f.server().take_message_body().await.ok_or("no body")?;
        assert!(!contains(&body, SECRET), "the exporter's output is cleaned");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_encode_over_its_ceiling_is_corrected_once_from_the_original() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(200_000, 1_000_000));
        // 9 454 bytes against a ceiling of 8 000, then 1 978.
        exporter.then_write(fixture("tagged.mp4"));
        exporter.then_write(fixture("tagged.m4a"));
        let prepared = queue.prepare_attachment(original, fit(8_000))?;
        let ready = prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        assert_eq!(ready.size_bytes(), 1_978);
        let rates: Vec<u64> = exporter
            .jobs()
            .iter()
            .filter_map(|job| match job.kind {
                ExportKind::Encode(settings) => match settings.video {
                    VideoRate::TwoPass { bps } => Some(bps),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(rates.len(), 2);
        assert!(rates[1] < rates[0], "{rates:?}");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_copy_tried_for_a_size_that_fails_its_check_gives_way_to_the_encode() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        // Small enough that the copy is tried first; its output fails the exporter's check.
        exporter.probe_as(video(200_000, 5_000));
        exporter.then_fail(ExportFailure::BadOutput);
        exporter.then_write(fixture("tagged.m4a"));
        let prepared = queue.prepare_attachment(original, fit(8_000))?;
        let ready = prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        assert_eq!(ready.size_bytes(), 1_978);
        let kinds: Vec<bool> = exporter
            .jobs()
            .iter()
            .map(|job| matches!(job.kind, ExportKind::Encode(_)))
            .collect();
        assert_eq!(kinds, [false, true], "the copy, then the encode");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_export_that_never_fits_fails_with_its_reason_and_is_never_sent() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(200_000, 1_000_000));
        exporter.then_write(fixture("tagged.mp4"));
        exporter.then_write(fixture("tagged.mp4"));
        let edit = fit(8_000);
        let prepared = queue.prepare_attachment(original.clone(), edit)?;
        assert_eq!(
            prepared.ready().await,
            Err(StagingFailure::Export(ExportError::Failed(
                ExportFailure::OverLimit
            )))
        );
        assert_eq!(exporter.jobs().len(), 2, "one correction, no more");
        let attachment =
            OutgoingAttachment::from_prepared("clip.mp4", &prepared, edit).ok_or("stale")?;
        queue
            .enqueue(channel, id(1), message_with(attachment), UnixMicros(0))
            .await?;
        let failed = state(&session, id(1), OperationState::Failed).await?;
        assert_eq!(
            failed.failure,
            Some(papo_sdk::OperationFailure::AttachmentRefused)
        );
        assert!(f.server().take_received_upload().await.is_none());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_lower_resolution_waits_for_consent() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        let mut facts = video(60_000_000, 300_000_000);
        if let Some(video) = facts.video.as_mut() {
            *video = VideoFacts::new(VideoCoding::H264, 1920, 1080);
        }
        exporter.probe_as(facts);
        let edit = fit(10 * 1024 * 1024);
        let prepared = queue.prepare_attachment(original.clone(), edit)?;
        let Err(StagingFailure::Export(ExportError::Refused(
            ExportRefusal::NeedsLowerResolution { short_side },
        ))) = prepared.ready().await
        else {
            return Err("consent is asked for first".into());
        };
        assert!(exporter.jobs().is_empty(), "nothing ran without consent");
        exporter.then_write(fixture("tagged.mp4"));
        let agreed = AttachmentEdit {
            allow_height: Some(short_side),
            ..edit
        };
        let prepared = queue.prepare_attachment(original, agreed)?;
        prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        assert_eq!(
            prepared.report().and_then(|report| report.short_side),
            Some(short_side)
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn progress_steps_wake_only_for_a_later_step_and_keep_nothing_alive() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(200_000, 1_000_000));
        exporter.then_write(fixture("tagged.m4a"));
        exporter.hold();
        let prepared = queue.prepare_attachment(original, fit(8_000))?;
        let mut steps = prepared.steps();
        while prepared.progress_permille() == 0 {
            assert!(steps.next().await, "a step, not the end");
        }
        // Halfway and held: nothing new has happened, so a new wait doesn't wake.
        let mut later = prepared.steps();
        {
            let mut waiting = std::pin::pin!(later.next());
            let mut context = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(waiting.as_mut().poll(&mut context).is_pending());
        }
        // The watcher holds nothing: dropping the handle stops the held job.
        drop(prepared);
        while later.next().await {}
        assert!(!later.next().await, "ended stays ended");
        while exporter.stopped() == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_video_sent_while_it_exports_waits_as_preparing() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(200_000, 1_000_000));
        exporter.then_write(fixture("tagged.mp4"));
        exporter.hold();
        let edit = fit(20_000);
        let prepared = queue.prepare_attachment(original, edit)?;
        let attachment =
            OutgoingAttachment::from_prepared("clip.mp4", &prepared, edit).ok_or("stale")?;
        drop(prepared);
        queue
            .enqueue(channel, id(1), message_with(attachment), UnixMicros(0))
            .await?;
        state(&session, id(1), OperationState::Preparing).await?;
        exporter.release();
        state(&session, id(1), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        assert_eq!(upload.files[0].filename, "clip.mp4");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn dropping_the_last_handle_stops_the_export_and_its_scratch_space_goes() -> Result {
    let (f, exporter) = exporting(both())?;
    let profile = f.profile.path().to_path_buf();
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(200_000, 1_000_000));
        exporter.hold();
        let prepared = queue.prepare_attachment(original, fit(20_000))?;
        let ended = prepared.ended();
        while exporter.jobs().is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        drop(prepared);
        ended.await;
        while exporter.stopped() == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        let scratch = papo_sdk::DataRoot::new(&profile).outgoing_scratch(session.account());
        let left = std::fs::read_dir(&scratch).map_or(0, Iterator::count);
        assert_eq!(left, 0, "no job directory left");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_export_edit_enqueued_without_a_preparation_is_prepared_off_the_lock() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(200_000, 1_000_000));
        exporter.then_write(fixture("tagged.mp4"));
        exporter.hold();
        let attachment =
            OutgoingAttachment::from_staged("clip.mp4", original).with_edit(fit(20_000));
        queue
            .enqueue(channel, id(1), message_with(attachment), UnixMicros(0))
            .await?;
        // The enqueue returned while the export is held: it never ran under the queue's lock.
        state(&session, id(1), OperationState::Preparing).await?;
        exporter.release();
        state(&session, id(1), OperationState::Sent).await?;
        assert_eq!(exporter.jobs().len(), 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn without_an_exporter_video_edits_fail_typed_and_m4a_has_no_grid() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        let prepared = queue.prepare_attachment(original, fit(20_000))?;
        assert_eq!(
            prepared.ready().await,
            Err(StagingFailure::Export(ExportError::Unavailable))
        );
        let m4a = queue
            .stage_attachment(std::io::Cursor::new(fixture("aac-only.m4a")))
            .await?;
        let papo_sdk::AttachmentInspection::Media(info) = queue.inspect_attachment(&m4a).await?
        else {
            return Err("not media".into());
        };
        assert_eq!(info.trimming, None);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn collection_during_an_export_leaves_its_scratch_and_source_alone() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(200_000, 1_000_000));
        exporter.then_write(fixture("tagged.mp4"));
        exporter.hold();
        let prepared = queue.prepare_attachment(original, fit(20_000))?;
        while exporter.jobs().is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        // A draft save runs collection, which sweeps old scratch space and unreferenced blobs:
        // the running job and the original it reads (referenced by nothing now) must stay.
        queue
            .save_draft(
                channel,
                DraftBody {
                    message: OutgoingMessage {
                        content: "typing".to_owned(),
                        ..Default::default()
                    },
                    mentions: Vec::new(),
                },
                UnixMicros(0),
                None,
            )
            .await?;
        exporter.release();
        prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn exact_draft_export_survives_a_new_draft_and_sends_only_the_captured_files() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(2_000_000, original.size_bytes()));
        exporter.then_write(fixture("tagged.mp4"));
        let edit = AttachmentEdit {
            trim: Some(TrimRange {
                start_us: 400_000,
                end_us: 1_300_000,
            }),
            ..Default::default()
        };
        let attachment = OutgoingAttachment::from_staged("clip.mp4", original).with_edit(edit);
        let captured = DraftBody {
            message: OutgoingMessage {
                content: "captured".into(),
                attachments: vec![
                    attachment,
                    OutgoingAttachment::from_bytes("details.txt", vec![42]),
                ],
                ..Default::default()
            },
            ..Default::default()
        };
        let revision = queue
            .save_draft(channel, captured, UnixMicros(1), None)
            .await?;
        exporter.hold();
        queue
            .enqueue_draft(channel, id(1), revision, UnixMicros(2))
            .await?;
        state(&session, id(1), OperationState::Preparing).await?;
        assert!(matches!(
            queue
                .enqueue_draft(channel, id(1), revision, UnixMicros(2))
                .await,
            Err(OutgoingError::AlreadyExists)
        ));
        state(&session, id(1), OperationState::Preparing).await?;
        let newer = queue
            .save_draft(
                channel,
                DraftBody {
                    message: OutgoingMessage {
                        content: "newer".into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                UnixMicros(3),
                Some(revision),
            )
            .await?;
        queue.cancel_upload(id(1)).await?;
        state(&session, id(1), OperationState::Failed).await?;
        queue.retry(id(1), RetryDecision::DefiniteFailure).await?;
        exporter.release();
        state(&session, id(1), OperationState::Sent).await?;
        let saved = queue.draft(channel).await?.ok_or("new draft lost")?;
        assert_eq!(saved.revision, newer);
        assert_eq!(saved.body.message.content, "newer");
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        assert_eq!(upload.files.len(), 2);
        assert_eq!(upload.files[1].filename, "details.txt");
        assert_eq!(f.server().outgoing_request_counts().await.accepted, 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
