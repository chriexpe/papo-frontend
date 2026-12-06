//! Automatic sizes over loopback with a scripted exporter: a compaction kept when it saves a
//! fifth, the original sent as it is (same bytes) when it doesn't, a trim's lossless cut when a
//! trimmed one doesn't, and an oversized source that no automatic size can send as it is.

use super::export_sources::oversized_mp4;
use super::export_video::{SECRET, both, contains, exporting, fixture, video};
use super::*;
use papo_sdk::{
    Anonymize, AttachmentEdit, ExportError, ExportFailure, ExportKind, MAX_ATTACHMENT_BYTES,
    SizeChoice, StagingFailure, TrimRange,
};

fn automatic(trim: Option<TrimRange>) -> AttachmentEdit {
    AttachmentEdit {
        trim,
        size: SizeChoice::Automatic {
            only_if_large: false,
            max_bytes: MAX_ATTACHMENT_BYTES,
        },
        ..AttachmentEdit::default()
    }
}

#[test]
fn a_compaction_that_saves_a_fifth_is_sent() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(400_000, 9_454));
        // 1 978 bytes against the 9 454 of the original: well under four fifths.
        exporter.then_write(fixture("tagged.m4a"));
        let prepared = queue.prepare_attachment(original, automatic(None))?;
        let ready = prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        assert_eq!(ready.size_bytes(), 1_978);
        let report = prepared.report().ok_or("a report")?;
        assert!(report.reencoded && report.compacted, "{report:?}");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_compaction_that_saves_too_little_keeps_the_original_bytes() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(400_000, 9_454));
        // As large as the original: past its ceiling, so it gives way.
        exporter.then_write(fixture("tagged.mp4"));
        let prepared = queue.prepare_attachment(original.clone(), automatic(None))?;
        let ready = prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        assert_eq!(ready.digest(), original.digest(), "the very same bytes");
        let report = prepared.report().ok_or("a report")?;
        assert!(!report.compacted && !report.reencoded, "{report:?}");
        let ceiling = exporter.jobs()[0].max_bytes;
        assert_eq!(
            ceiling,
            9_454 - 9_454 / 5,
            "stopped at the guard, not run to the end"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_anonymized_original_kept_as_it_is_is_still_cleaned() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(400_000, 9_454));
        exporter.then_fail(ExportFailure::OverLimit);
        let edit = AttachmentEdit {
            anonymize: Anonymize::Required,
            ..automatic(None)
        };
        let prepared = queue.prepare_attachment(original.clone(), edit)?;
        let ready = prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        assert_ne!(ready.digest(), original.digest(), "cleaned");
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut queue.open_staged(&ready).await?, &mut bytes)?;
        assert!(!contains(&bytes, SECRET));
        assert!(prepared.report().is_some_and(|report| !report.compacted));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_trimmed_compaction_that_saves_too_little_sends_the_lossless_cut() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(400_000, 9_454));
        exporter.then_write(fixture("tagged.mp4"));
        exporter.then_write(fixture("tagged.m4a"));
        let trim = TrimRange {
            start_us: 250_000,
            end_us: 400_000,
        };
        let prepared = queue.prepare_attachment(original, automatic(Some(trim)))?;
        prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        let kinds: Vec<ExportKind> = exporter.jobs().iter().map(|job| job.kind).collect();
        assert!(matches!(
            kinds[..],
            [ExportKind::Encode(_), ExportKind::Remux]
        ));
        let report = prepared.report().ok_or("a report")?;
        assert!(!report.compacted && !report.reencoded, "{report:?}");
        assert_eq!(report.range.map(|range| range.start_us), Some(200_000));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_oversized_source_is_never_kept_as_it_is() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue.stage_attachment(oversized_mp4(1)).await?;
        exporter.probe_as(video(400_000, MAX_ATTACHMENT_BYTES + 1));
        // The compaction stops at its guard: not worth it.
        exporter.then_fail(ExportFailure::OverLimit);
        let prepared = queue.prepare_attachment(original, automatic(None))?;
        let failure = prepared.ready().await.err().ok_or("it fails")?;
        assert!(
            matches!(
                failure,
                StagingFailure::Export(ExportError::Failed(ExportFailure::OverLimit))
            ),
            "{failure:?}"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_standing_automatic_size_never_makes_a_file_fail() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        let standing = AttachmentEdit {
            size: SizeChoice::Automatic {
                only_if_large: false,
                max_bytes: MAX_ATTACHMENT_BYTES,
            },
            ..AttachmentEdit::default()
        };
        // The tools don't read it (nothing probed): it goes as it is.
        let unread = queue.prepare_attachment(original.clone(), standing)?;
        let ready = unread.ready().await.map_err(|why| format!("{why:?}"))?;
        assert_eq!(ready.digest(), original.digest());
        // The encode fails: the same.
        exporter.probe_as(video(400_000, 9_454));
        exporter.then_fail(ExportFailure::Failed);
        let failed = queue.prepare_attachment(original.clone(), standing)?;
        let ready = failed.ready().await.map_err(|why| format!("{why:?}"))?;
        assert_eq!(ready.digest(), original.digest());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_video_the_sdk_does_not_export_goes_as_it_is_under_an_automatic_size() -> Result {
    let (f, _exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        // Neither a picture nor a container the SDK reads (an AVI, an MPEG-TS…).
        let original = queue
            .stage_attachment(std::io::Cursor::new(b"RIFF\0\0\0\0AVI LIST".repeat(64)))
            .await?;
        for size in [
            SizeChoice::Automatic {
                only_if_large: true,
                max_bytes: MAX_ATTACHMENT_BYTES,
            },
            SizeChoice::Smaller {
                max_bytes: MAX_ATTACHMENT_BYTES,
            },
        ] {
            let edit = AttachmentEdit {
                size,
                ..AttachmentEdit::default()
            };
            let prepared = queue.prepare_attachment(original.clone(), edit)?;
            let ready = prepared.ready().await.map_err(|why| format!("{why:?}"))?;
            assert_eq!(ready.digest(), original.digest(), "{size:?}");
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_smaller_file_over_the_room_falls_back_to_its_fit_and_reports_it() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        // 4 s and 50 MB against a room of 2 MB: the quality encode fails, the fit writes
        // 1 978 bytes.
        exporter.probe_as(video(4_000_000, 50_000_000));
        exporter.then_fail(ExportFailure::Failed);
        exporter.then_write(fixture("tagged.m4a"));
        let edit = AttachmentEdit {
            size: SizeChoice::Smaller {
                max_bytes: 2_000_000,
            },
            ..AttachmentEdit::default()
        };
        let prepared = queue.prepare_attachment(original, edit)?;
        let ready = prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        assert_eq!(ready.size_bytes(), 1_978);
        let report = prepared.report().ok_or("a report")?;
        assert!(report.compacted && report.reencoded, "{report:?}");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_full_disk_over_the_room_is_tried_again_not_called_too_large() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        exporter.probe_as(video(400_000, 50_000));
        exporter.then_fail(ExportFailure::Io(std::io::ErrorKind::StorageFull));
        let edit = AttachmentEdit {
            size: SizeChoice::Automatic {
                only_if_large: false,
                max_bytes: 8_000,
            },
            ..AttachmentEdit::default()
        };
        let prepared = queue.prepare_attachment(original, edit)?;
        let failure = prepared.ready().await.err().ok_or("it fails")?;
        assert!(
            matches!(
                failure,
                StagingFailure::Export(ExportError::Failed(ExportFailure::Io(
                    std::io::ErrorKind::StorageFull
                )))
            ),
            "{failure:?}"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
