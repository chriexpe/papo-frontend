//! Oversized export quota proof using one persisted source and exact physical accounting.
//! Profile-wide competing-copy and lifecycle scenarios remain in the parent module.

use super::*;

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

/// Exercises export under the measured source charge plus the unchanged scratch allowance.
pub(super) fn exercise_export() -> Result {
    let (mut f, exporter) = exporting(both())?;
    let input = 300 * MIB;
    let output = 90 * MIB;
    let (account, channel) = source_with_exact_export_room(&mut f, input)?;
    f.run(async {
        let session = f.client().handle().wait_for_session(account).await?;
        fixture::online(&session).await?;
        let queue = session.outgoing();
        let draft = queue.draft(channel).await?.ok_or("missing source draft")?;
        let original = draft.body.message.attachments[0]
            .staged()
            .ok_or("missing staged source")?
            .clone();
        let original_allocation = staged_allocation(&queue, &original).await?;
        assert_eq!(original.size_bytes(), input);
        let export_room = f.config.disk.staging_bytes - input.max(original_allocation);
        assert_eq!(
            export_room,
            157 * MIB,
            "only the existing export reservation remains after charging the source"
        );
        assert!(export_room < 2 * output, "a second output cannot fit");
        let header = mp4_padding(u32::try_from(input)?);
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
        assert!(!crate::export_video::contains(
            &cleaned_prefix,
            crate::export_video::SECRET
        ));
        let report = f.client().handle().disk_usage().await?;
        let result_allocation = staged_allocation(&queue, &result).await?;
        assert_eq!(report.outgoing_bytes, original_allocation + result_allocation);
        assert_eq!(report.staging_bytes, original_allocation);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

/// Keeps the same source across reopening with exactly its charge plus the export reservation.
fn source_with_exact_export_room(
    fixture: &mut Fixture,
    input: u64,
) -> Result<(papo_sdk::AccountId, Uuid)> {
    let (account, channel, physical) = fixture.run(async {
        let (session, channel) = signed_in(fixture).await?;
        let queue = session.outgoing();
        let stream = Cursor::new(mp4_padding(u32::try_from(input)?))
            .chain(std::io::repeat(7))
            .take(input);
        let original = queue.stage_attachment(stream).await?;
        let physical = staged_allocation(&queue, &original).await?;
        queue
            .save_draft(
                channel,
                DraftBody {
                    message: OutgoingMessage {
                        attachments: vec![OutgoingAttachment::from_staged(
                            "source.mp4",
                            original,
                        )],
                        ..Default::default()
                    },
                    ..Default::default()
                },
                UnixMicros(0),
                Some(0),
            )
            .await?;
        Ok::<_, Box<dyn std::error::Error>>((session.account(), channel, physical))
    })??;
    // Allocation can exceed logical bytes even for a fully written, block-aligned source.
    // The durable reference keeps this exact file; reopening changes only the configured cap.
    fixture.config.disk.staging_bytes = input.max(physical) + 157 * MIB;
    fixture.reopen()?;
    Ok((account, channel))
}

async fn staged_allocation(
    queue: &papo_sdk::OutgoingService,
    source: &papo_sdk::StagedAttachment,
) -> Result<u64> {
    let file = queue.open_staged(source).await?;
    Ok(fs2::FileExt::allocated_size(&file)?)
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
