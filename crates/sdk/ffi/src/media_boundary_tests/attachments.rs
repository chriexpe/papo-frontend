//! Preparation provenance and explicitly retained outbox attachments survive boundary roundtrips.
use super::{operation_state, replace_draft_and_collect, text_channel};
use crate::{
    error::FfiError,
    test_support::{Harness, TestResult},
};
use papo_sdk_ui::sdk;
use std::io::Read;

#[test]
fn prepared_attachment_roundtrip_retains_applied_bytes_and_rejects_a_changed_edit() -> TestResult {
    use crate::{attachment_edit::FfiTrimRange, outgoing_payload::FfiOutgoingAttachment};
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-prepared")?;
    h.run(async {
        let (_, channel) = text_channel(&h, &session, "ffi-prepared").await?;
        let queue = session.inner.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(
                include_bytes!("../../../core/src/av_containers/testdata/tagged.wav").as_slice(),
            ))
            .await?;
        let edit = sdk::AttachmentEdit {
            anonymize: sdk::Anonymize::Off,
            trim: Some(sdk::TrimRange {
                start_us: 20_000,
                end_us: 90_000,
            }),
            ..Default::default()
        };
        let prepared = queue.prepare_attachment(original, edit)?;
        let ready = prepared
            .ready()
            .await
            .map_err(|reason| format!("preparation failed: {reason:?}"))?;
        let original = sdk::OutgoingAttachment::from_prepared("memo.wav", &prepared, edit)
            .ok_or("stale preparation")?;
        let boundary = FfiOutgoingAttachment::from(&original);
        let roundtrip: sdk::OutgoingAttachment = boundary.clone().try_into()?;
        let sent = sdk::Uuid::from_u128(101);
        queue
            .enqueue(
                channel,
                sent,
                sdk::OperationKind::Message(sdk::OutgoingMessage {
                    attachments: vec![roundtrip],
                    ..Default::default()
                }),
                sdk::UnixMicros(0),
            )
            .await?;
        operation_state(&queue, sent, sdk::OperationState::Sent).await?;
        let upload = h
            .server()
            .take_received_upload()
            .await
            .ok_or("upload missing")?;
        assert_eq!(
            upload.files[0].sha256,
            *ready.digest(),
            "prepared output must not be trimmed twice"
        );
        let mut changed = boundary;
        changed.edit.trim = Some(FfiTrimRange {
            start_us: 0,
            end_us: 50_000,
        });
        let changed: sdk::OutgoingAttachment = changed.try_into()?;
        let rejected = sdk::Uuid::from_u128(102);
        let result = queue
            .enqueue(
                channel,
                rejected,
                sdk::OperationKind::Message(sdk::OutgoingMessage {
                    attachments: vec![changed],
                    ..Default::default()
                }),
                sdk::UnixMicros(0),
            )
            .await;
        match result {
            Ok(()) => {
                let operation =
                    operation_state(&queue, rejected, sdk::OperationState::Failed).await?;
                assert_eq!(
                    operation.failure,
                    Some(sdk::OperationFailure::AttachmentRefused)
                );
            }
            Err(sdk::OutgoingError::InvalidInput) => {}
            Err(reason) => {
                return Err(format!("unexpected edited-preparation refusal: {reason:?}").into());
            }
        }
        assert!(
            h.server().take_received_upload().await.is_none(),
            "changed prepared bytes cannot be dispatched"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn projected_operations_carry_metadata_and_preview_ownership_is_explicit() -> TestResult {
    use crate::{
        attachment_edit::default_attachment_edit,
        outgoing_attachment_records::FfiAttachmentAvailability,
        outgoing_errors::FfiOutgoingError,
        outgoing_payload::{
            FfiAttachmentPayload, FfiOperationKind, FfiOutgoingAttachment, FfiOutgoingMessage,
        },
    };
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-projection-owner")?;
    h.run(async {
        let (channel, channel_id) = text_channel(&h, &session, "ffi-projection-owner").await?;
        let input = session.begin_attachment_input()?;
        let pending = input.pending();
        input.write(b"explicit preview owner".to_vec()).await?;
        input.finish().await?;
        let source = pending.wait().await?;
        let payload = FfiOutgoingMessage {
            content: "presentation has no file ownership".into(),
            reply_to: None,
            embeds: Vec::new(),
            gif: None,
            emoji: Vec::new(),
            attachments: vec![FfiOutgoingAttachment {
                filename: "preview.bin".into(),
                payload: FfiAttachmentPayload::Staged {
                    file: source.clone(),
                },
                edit: default_attachment_edit(),
                spoiler: false,
            }],
        };
        let outgoing = session.outgoing();
        let local = sdk::Uuid::from_u128(301);
        let mut held = h.server().hold_next_request("POST", "/messages").await?;
        outgoing
            .enqueue(
                channel.clone(),
                local.to_string(),
                FfiOperationKind::Message { message: payload },
                0,
            )
            .await?;
        held.wait_started().await?;
        source.release();
        pending.release();
        drop(input);
        let observation = outgoing.observe_changes().await?;
        let snapshot = observation.snapshot()?;
        let operation = snapshot
            .operations
            .iter()
            .find(|item| item.id == local.to_string())
            .ok_or("operation missing")?;
        let FfiOperationKind::Message { message } = &operation.kind else {
            return Err("message kind missing".into());
        };
        let FfiAttachmentPayload::Observed { metadata } = &message.attachments[0].payload else {
            return Err("operation presentation retained an attachment capability".into());
        };
        assert_eq!(metadata.availability, FfiAttachmentAvailability::Staged);
        assert_eq!(metadata.size_bytes, Some(22));
        let rejected = outgoing
            .enqueue(
                channel,
                sdk::Uuid::from_u128(302).to_string(),
                operation.kind.clone(),
                0,
            )
            .await;
        assert!(matches!(
            rejected,
            Err(FfiOutgoingError::Boundary {
                reason: FfiError::InvalidInput | FfiError::Unsupported
            })
        ));
        let captured = outgoing.capture_attachment(local.to_string(), 0).await?;
        let captured: sdk::OutgoingAttachment = captured.try_into()?;
        let held_source = captured.staged().ok_or("explicit source unavailable")?;
        observation.cancel();
        held.release();
        operation_state(&session.inner.outgoing(), local, sdk::OperationState::Sent).await?;
        // This enters the same SDK serial lane after Sent and runs orphan collection before
        // returning. Readability below must come from capture ownership, not delayed deletion.
        replace_draft_and_collect(&session, channel_id).await?;
        let mut file = session.inner.outgoing().open_staged(held_source).await?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"explicit preview owner");
        assert_eq!(h.server().outgoing_request_counts().await.accepted, 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}
