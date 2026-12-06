//! Sources kept for an export edit over loopback: an oversized video staged for its trim or size
//! and never sent as it is, a draft that keeps the original and its edit across a reload without
//! exporting, and an M4A cut on its own AAC frames by a copy.

use super::export_video::{both, exporting, fixture, message_with, video};
use super::*;
use papo_sdk::{
    AttachmentEdit, AttachmentInspection, ExportKind, MAX_ATTACHMENT_BYTES, SizeChoice,
    StagingFailure, TrimRange,
};
use std::io::Read;

/// A real MP4 followed by a zero `free` box, `MAX_ATTACHMENT_BYTES + extra` bytes in all,
/// streamed without holding it in memory.
pub(super) fn oversized_mp4(extra: u64) -> impl Read + Send + 'static {
    let head = fixture("tagged.mp4");
    let total = MAX_ATTACHMENT_BYTES + extra;
    let free_bytes = total - head.len() as u64;
    let mut free = Vec::with_capacity(16);
    free.extend_from_slice(&1_u32.to_be_bytes());
    free.extend_from_slice(b"free");
    free.extend_from_slice(&free_bytes.to_be_bytes());
    std::io::Cursor::new(head)
        .chain(std::io::Cursor::new(free))
        .chain(std::io::repeat(0).take(free_bytes - 16))
}

fn fit(max_bytes: u64) -> AttachmentEdit {
    AttachmentEdit {
        size: SizeChoice::FitTo { max_bytes },
        ..AttachmentEdit::default()
    }
}

fn draft_with(attachment: OutgoingAttachment) -> DraftBody {
    DraftBody {
        message: OutgoingMessage {
            attachments: vec![attachment],
            ..Default::default()
        },
        mentions: Vec::new(),
    }
}

#[test]
fn an_oversized_video_is_kept_for_its_edit_and_never_sent_as_it_is() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let source = queue.stage_attachment(oversized_mp4(1)).await?;
        assert!(source.needs_preparation());
        assert_eq!(source.size_bytes(), MAX_ATTACHMENT_BYTES + 1);
        // As it is: kept by the draft (it survives a relaunch), refused by Send.
        let unedited = OutgoingAttachment::from_staged("big.mp4", source.clone());
        queue
            .save_draft(channel, draft_with(unedited.clone()), UnixMicros(0), None)
            .await?;
        let draft = queue.draft(channel).await?.ok_or("no draft")?;
        assert_eq!(draft.body.message.attachments[0].staged(), Some(&source));
        assert!(matches!(
            queue
                .enqueue(channel, id(1), message_with(unedited), UnixMicros(0))
                .await,
            Err(OutgoingError::InvalidInput)
        ));
        // With a size: kept in the draft, and sent as the export's result.
        let edited =
            OutgoingAttachment::from_staged("big.mp4", source.clone()).with_edit(fit(20_000));
        queue
            .save_draft(channel, draft_with(edited.clone()), UnixMicros(0), None)
            .await?;
        exporter.probe_as(video(200_000, source.size_bytes()));
        exporter.then_write(fixture("tagged.mp4"));
        queue
            .enqueue(channel, id(2), message_with(edited), UnixMicros(0))
            .await?;
        state(&session, id(2), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        assert_eq!(
            upload.files[0].size_bytes,
            fixture("tagged.mp4").len() as u64
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn only_video_may_pass_the_attachment_limit() -> Result {
    let (f, _exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let large_text = std::io::repeat(b'a').take(MAX_ATTACHMENT_BYTES + 1);
        assert!(matches!(
            queue.stage_attachment(large_text).await,
            Err(OutgoingError::InvalidInput)
        ));
        let pending = queue.begin_staging(std::io::repeat(b'a').take(MAX_ATTACHMENT_BYTES + 1))?;
        assert_eq!(pending.staged().await, Err(StagingFailure::TooLarge));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_draft_keeps_the_original_and_its_export_edit_without_exporting() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(fixture("tagged.mp4")))
            .await?;
        let edit = AttachmentEdit {
            trim: Some(TrimRange {
                start_us: 100_000,
                end_us: 400_000,
            }),
            ..fit(30_000)
        };
        let attachment =
            OutgoingAttachment::from_staged("clip.mp4", original.clone()).with_edit(edit);
        queue
            .save_draft(channel, draft_with(attachment), UnixMicros(0), None)
            .await?;
        let draft = queue.draft(channel).await?.ok_or("no draft")?;
        let restored = &draft.body.message.attachments[0];
        assert_eq!(restored.edit(), &edit);
        assert_eq!(
            restored.staged(),
            Some(&original),
            "the original, not a result"
        );
        assert!(exporter.jobs().is_empty(), "a saved draft exports nothing");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_m4a_trim_is_a_copy_cut_on_its_aac_frames() -> Result {
    let (f, exporter) = exporting(both())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let m4a = queue
            .stage_attachment(std::io::Cursor::new(fixture("aac-only.m4a")))
            .await?;
        let AttachmentInspection::Media(info) = queue.inspect_attachment(&m4a).await? else {
            return Err("not media".into());
        };
        let grid = info.trimming.ok_or("no grid with an exporter")?;
        let mut facts = papo_sdk::MediaFacts::new(
            papo_sdk::ProbedContainer::Mp4,
            grid.duration_us(),
            m4a.size_bytes(),
        );
        facts.audio = vec![papo_sdk::AudioFacts::new(
            papo_sdk::AudioCoding::Aac,
            1,
            16_000,
        )];
        exporter.probe_as(facts);
        exporter.then_write(fixture("aac-only.m4a"));
        let edit = AttachmentEdit {
            trim: Some(TrimRange {
                start_us: 100_000,
                end_us: 300_000,
            }),
            ..AttachmentEdit::default()
        };
        let prepared = queue.prepare_attachment(m4a, edit)?;
        prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        let jobs = exporter.jobs();
        let kept = TrimRange {
            start_us: 64_000,
            end_us: 320_000,
        };
        assert_eq!(
            (jobs[0].range, jobs[0].kind),
            (Some(kept), ExportKind::Remux)
        );
        assert_eq!(
            prepared.report().and_then(|report| report.range),
            Some(kept)
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
