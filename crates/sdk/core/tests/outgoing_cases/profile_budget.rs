//! Profile-wide outgoing admission crosses stream copies, outbox references and export scratch.

use super::export_video::{both, exporting, fixture as clip, message_with, video};
use super::*;
use papo_sdk::{AttachmentEdit, DataRoot, SizeChoice, StagingFailure};
use std::io::{Cursor, Read};

const MIB: u64 = 1024 * 1024;

#[test]
fn a_held_export_and_a_smaller_copy_share_the_profile_allowance() -> Result {
    let (mut f, exporter) = exporting(both())?;
    f.config.disk.staging_bytes = 160 * MIB;
    f.reopen()?;
    f.run(async {
        let (session, _) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(Cursor::new(clip("tagged.mp4")))
            .await?;
        exporter.probe_as(video(200_000, 1_000_000));
        exporter.then_write(clip("tagged.mp4"));
        exporter.then_write(clip("tagged.mp4"));
        exporter.hold();
        let edit = AttachmentEdit {
            size: SizeChoice::FitTo { max_bytes: 20_000 },
            ..Default::default()
        };
        let prepared = queue.prepare_attachment(original.clone(), edit)?;
        let mut steps = prepared.steps();
        while prepared.progress_permille() == 0 {
            assert!(steps.next().await);
        }
        // An export claims 157 MiB for its capped output and work files. This 4 MiB
        // stream fails while it is in flight. Finishing the job frees the claim.
        let staged = queue.begin_staging(std::io::repeat(8).take(4 * MIB))?;
        let second = queue.prepare_attachment(
            original,
            AttachmentEdit {
                size: SizeChoice::FitTo { max_bytes: 19_000 },
                ..edit
            },
        )?;
        let result = staged.staged().await;
        assert_eq!(
            exporter.jobs().len(),
            1,
            "the profile export slot serializes workspace"
        );
        exporter.release();
        prepared.ready().await.map_err(|why| format!("{why:?}"))?;
        second.ready().await.map_err(|why| format!("{why:?}"))?;
        assert_eq!(exporter.jobs().len(), 2);
        assert!(matches!(result, Err(StagingFailure::Budget)));
        let after = queue
            .stage_attachment(std::io::repeat(8).take(4 * MIB))
            .await?;
        assert_eq!(after.size_bytes(), 4 * MIB);
        let root = DataRoot::new(f.profile.path());
        for entry in std::fs::read_dir(root.outgoing_files(session.account()))? {
            assert!(!entry?.file_name().to_string_lossy().starts_with(".tmp-"));
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

fn mp4_padding(total: u32) -> Vec<u8> {
    // Drop the fixture's out-of-container phone trailer, so the new box is part of the movie.
    let tagged = clip("tagged.mp4");
    let mut bytes = tagged
        .strip_suffix(b"SEFHSAMSUNG-TRAILER-GPS-SECRET-48.8584N")
        .unwrap()
        .to_vec();
    let padding = total - u32::try_from(bytes.len()).unwrap();
    bytes.extend(padding.to_be_bytes());
    bytes.extend(b"free");
    bytes
}

#[test]
fn an_oversized_source_leaves_room_to_clean_and_promote_a_large_export() -> Result {
    let (mut f, exporter) = exporting(both())?;
    let input = 300 * MIB;
    let output = 90 * MIB;
    f.config.disk.staging_bytes = input + 157 * MIB;
    f.reopen()?;
    f.run(async {
        let (session, _) = signed_in(&f).await?;
        let queue = session.outgoing();
        let header = mp4_padding(u32::try_from(input)?);
        let stream = Cursor::new(header.clone())
            .chain(std::io::repeat(7))
            .take(input);
        let original = queue.stage_attachment(stream).await?;
        let mut encoded = mp4_padding(u32::try_from(output)?);
        encoded.resize(usize::try_from(output)?, 8);
        exporter.probe_as(video(2_000_000, input));
        exporter.then_write(encoded);
        let edit = AttachmentEdit {
            size: SizeChoice::FitTo {
                max_bytes: 100 * MIB,
            },
            anonymize: papo_sdk::Anonymize::Required,
            ..Default::default()
        };
        let prepared = queue.prepare_attachment(original.clone(), edit)?;
        let result = match prepared.ready().await {
            Ok(result) => result,
            Err(why) => {
                let context =
                    export_allocation_context(&f, &session, &original, exporter.jobs().len()).await;
                return Err(format!("{why:?}; {context}").into());
            }
        };
        assert_eq!(result.size_bytes(), output);
        assert_eq!(exporter.jobs().len(), 1);
        let mut original_prefix = vec![0; header.len()];
        queue
            .open_staged(&original)
            .await?
            .read_exact(&mut original_prefix)?;
        assert_eq!(original_prefix, header);
        let mut cleaned_prefix = vec![0; original_prefix.len()];
        queue
            .open_staged(&result)
            .await?
            .read_exact(&mut cleaned_prefix)?;
        assert!(!super::export_video::contains(
            &cleaned_prefix,
            super::export_video::SECRET
        ));
        let report = f.client().handle().disk_usage().await?;
        assert_eq!(report.outgoing_bytes, input + output);
        assert_eq!(report.staging_bytes, input);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

/// Measures only after a failure; an unavailable measurement never hides the original cause.
async fn export_allocation_context(
    fixture: &Fixture,
    session: &Session,
    source: &papo_sdk::StagedAttachment,
    jobs: usize,
) -> String {
    let physical = match session.outgoing().open_staged(source).await {
        Ok(file) => fs2::FileExt::allocated_size(&file).ok(),
        Err(_) => None,
    };
    let outgoing = fixture
        .client()
        .handle()
        .disk_usage()
        .await
        .ok()
        .map(|report| report.outgoing_bytes);
    format!(
        "export_jobs={jobs}, source_logical_bytes={}, source_physical_bytes={physical:?}, \
         configured_cap_bytes={}, measured_outgoing_bytes={outgoing:?}",
        source.size_bytes(),
        fixture.config.disk.staging_bytes,
    )
}

#[test]
fn lack_of_export_allowance_is_a_quota_refusal_before_running_the_exporter() -> Result {
    let (mut f, exporter) = exporting(both())?;
    f.config.disk.staging_bytes = 16 * MIB;
    f.reopen()?;
    f.run(async {
        let (session, _) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = queue
            .stage_attachment(Cursor::new(clip("tagged.mp4")))
            .await?;
        exporter.probe_as(video(2_000_000, original.size_bytes()));
        let edit = AttachmentEdit {
            size: SizeChoice::FitTo { max_bytes: 20_000 },
            ..Default::default()
        };
        let prepared = queue.prepare_attachment(original, edit)?;
        assert!(matches!(
            prepared.ready().await,
            Err(StagingFailure::Budget)
        ));
        assert_eq!(exporter.jobs().len(), 0);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

/// Blocks after a full reservation slice has physically reached the temporary file.
struct PausedCopy {
    prefix: std::io::Take<std::io::Repeat>,
    paused: Option<tokio::sync::oneshot::Sender<()>>,
    resume: std::sync::mpsc::Receiver<()>,
}

impl Read for PausedCopy {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.prefix.read(buf)?;
        if n == 0
            && let Some(paused) = self.paused.take()
        {
            paused
                .send(())
                .map_err(|()| std::io::ErrorKind::BrokenPipe)?;
            self.resume
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|_| std::io::ErrorKind::TimedOut)?;
            buf[0] = 1;
            return Ok(1);
        }
        Ok(n)
    }
}

#[test]
fn concurrent_small_copies_and_inline_input_respect_the_cap_and_release_cancelled_bytes() -> Result
{
    let mut f = Fixture::new(Config::default())?;
    f.config.disk.staging_bytes = 12 * MIB;
    f.reopen()?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let (paused, entered) = tokio::sync::oneshot::channel();
        let (resume, gate) = std::sync::mpsc::channel();
        let pending = queue.begin_staging(PausedCopy {
            prefix: std::io::repeat(1).take(8 * MIB),
            paused: Some(paused),
            resume: gate,
        })?;
        entered.await?;
        let client = f.client().handle();
        assert_eq!(client.disk_usage().await?.outgoing_bytes, 8 * MIB);
        let blocked = queue.begin_staging(std::io::repeat(2).take(5 * MIB))?;
        assert!(matches!(
            blocked.staged().await,
            Err(StagingFailure::Budget)
        ));
        let inline = OutgoingAttachment::from_bytes("inline.bin", vec![3; 5 * 1024 * 1024]);
        assert!(matches!(
            queue
                .enqueue(channel, id(4), message_with(inline), UnixMicros(0))
                .await,
            Err(OutgoingError::Budget)
        ));
        let ended = pending.ended();
        drop(pending);
        resume.send(())?;
        ended.await;
        assert_eq!(client.disk_usage().await?.outgoing_bytes, 0);
        let staged = queue
            .stage_attachment(std::io::repeat(4).take(12 * MIB))
            .await?;
        assert_eq!(staged.size_bytes(), 12 * MIB);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

async fn expect_state(
    session: &Session,
    n: u128,
    wanted: OperationState,
) -> Result<std::sync::Arc<papo_sdk::Operation>> {
    if let Ok(result) = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        state(session, id(n), wanted),
    )
    .await
    {
        return result;
    }
    let snapshot = session.outgoing().subscribe().await?;
    let observed = snapshot
        .borrow()
        .operations
        .iter()
        .map(|op| (op.id, op.state))
        .collect::<Vec<_>>();
    Err(format!("expected operation {n} in {wanted:?}; observed {observed:?}").into())
}

async fn check_recovered_files(session: &Session) -> Result {
    let queue = session.outgoing();
    for (n, wanted) in [
        (1, OperationState::Failed),
        (2, OperationState::Queued),
        (3, OperationState::Unknown),
    ] {
        let op = expect_state(session, n, wanted).await?;
        let OperationKind::Message(body) = op.kind.as_ref() else {
            panic!("expected message")
        };
        let staged = body.attachments[0].staged().unwrap();
        assert_eq!(staged.size_bytes(), MIB);
        let mut reader = queue.open_staged(staged).await?;
        let mut byte = [0];
        reader.read_exact(&mut byte)?;
        assert_eq!(byte[0], if n == 3 { 2 } else { 1 });
    }
    Ok(())
}

async fn enqueue_rejected_reply(
    session: &Session,
    channel: Uuid,
    file: OutgoingAttachment,
) -> Result {
    // Reject a missing reply target only after the fixture has read the whole upload.
    // A scripted error sent on headers may close a still-writing transport ambiguously.
    let missing_reply = OutgoingMessage {
        reply_to: Some(MessageTarget::Remote(id(999))),
        attachments: vec![file],
        ..Default::default()
    };
    session
        .outgoing()
        .enqueue(
            channel,
            id(1),
            OperationKind::Message(missing_reply),
            UnixMicros(1),
        )
        .await?;
    let failed = expect_state(session, 1, OperationState::Failed).await?;
    assert_eq!(
        failed.failure,
        Some(papo_sdk::OperationFailure::Rejected(404))
    );
    Ok(())
}

#[test]
fn shared_physical_files_and_durable_operations_survive_a_lowered_quota() -> Result {
    let mut f = Fixture::new(Config::default())?;
    // Both channels must be in the authoritative resource snapshot before dispatch starts.
    let other = f
        .run(f.server().create_channel("unknown"))??
        .id
        .unwrap()
        .parse()?;
    let (session, channel) = f.run(signed_in(&f))??;
    let account = session.account();
    f.run(async {
        let queue = session.outgoing();
        let blob = queue.stage_attachment(std::io::repeat(1).take(MIB)).await?;
        let duplicate = queue.stage_attachment(std::io::repeat(1).take(MIB)).await?;
        assert_eq!(blob.digest(), duplicate.digest());
        let file = OutgoingAttachment::from_staged("first.bin", blob.clone());
        enqueue_rejected_reply(&session, channel, file).await?;
        let queued = OutgoingAttachment::from_staged("queued.bin", duplicate);
        queue
            .enqueue(channel, id(2), message_with(queued), UnixMicros(2))
            .await?;
        let unknown = queue.stage_attachment(std::io::repeat(2).take(MIB)).await?;
        f.server().fail_next_rest("POST", "/messages", 500).await?;
        queue
            .enqueue(
                other,
                id(3),
                message_with(OutgoingAttachment::from_staged("other.bin", unknown)),
                UnixMicros(3),
            )
            .await?;
        expect_state(&session, 3, OperationState::Unknown).await?;
        assert_eq!(
            f.client().handle().disk_usage().await?.outgoing_bytes,
            2 * MIB
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    drop(session);
    f.config.disk.staging_bytes = MIB;
    f.reopen()?;
    f.run(async {
        let client = f.client().handle();
        let session = client.wait_for_session(account).await?;
        fixture::online(&session).await?;
        let queue = session.outgoing();
        let report = client.trim_disk().await?;
        assert!(!report.pressure);
        assert_eq!(
            report.ordinary_bytes,
            report.allocated_bytes - report.outgoing_bytes
        );
        assert!(report.outgoing_bytes > report.staging_budget_bytes);
        check_recovered_files(&session).await?;
        // Adding a reference consumes no disk, even after a previous build exceeded the new cap.
        let op = expect_state(&session, 1, OperationState::Failed).await?;
        let OperationKind::Message(body) = op.kind.as_ref() else {
            unreachable!()
        };
        queue
            .save_draft(
                channel,
                DraftBody {
                    message: body.clone(),
                    mentions: vec![],
                },
                UnixMicros(4),
                None,
            )
            .await?;
        assert!(matches!(
            queue.stage_attachment(Cursor::new([3])).await,
            Err(OutgoingError::Budget)
        ));
        assert_eq!(f.server().outgoing_request_counts().await.requests, 2);
        // Release Queued first so discarding its blocker cannot dispatch it.
        for n in [2, 1, 3] {
            queue.discard(id(n)).await?;
        }
        queue
            .save_draft(channel, DraftBody::default(), UnixMicros(5), None)
            .await?;
        assert_eq!(client.disk_usage().await?.outgoing_bytes, 0);
        let next = queue.stage_attachment(std::io::repeat(3).take(MIB)).await?;
        assert_eq!(next.size_bytes(), MIB);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
#[ignore = "requires TMPDIR on a private filesystem with less than 32 MiB free"]
fn a_small_source_refuses_real_low_filesystem_headroom() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let client = f.client().handle();
        let queue = session.outgoing();
        assert!(fs2::available_space(f.profile.path())? < 32 * MIB);
        let source = queue.stage_attachment(Cursor::new(vec![1; 4096])).await;
        let full = |error: OutgoingError| {
            matches!(
                error, OutgoingError::Storage(papo_sdk::StorageError::Io(ref e))
                    if e.kind() == std::io::ErrorKind::StorageFull
            )
        };
        assert!(source.is_err_and(full));
        let inline = OutgoingAttachment::from_bytes("inline.bin", vec![2; 4096]);
        let sent = queue
            .enqueue(channel, id(1), message_with(inline), UnixMicros(0))
            .await;
        assert!(sent.is_err_and(full));
        assert_eq!(client.disk_usage().await?.outgoing_bytes, 0);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
