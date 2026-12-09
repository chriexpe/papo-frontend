//! Captured editor payloads own their sources across UI disposal and newer durable drafts.
use super::{operation_state, replace_draft_and_collect, text_channel};
use crate::{
    error::FfiError,
    test_support::{Harness, TestResult},
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

#[test]
fn composer_captures_own_their_files_before_tile_disposal_and_admit_only_once() -> TestResult {
    use crate::{
        attachment_edit::default_attachment_edit,
        composer::{FfiAdmissionFailure, FfiComposerError},
        outgoing_payload::{
            FfiAttachmentPayload, FfiDraftBody, FfiOutgoingAttachment, FfiOutgoingMessage,
        },
    };
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-capture")?;
    h.run(async {
        let (channel, _) = text_channel(&h, &session, "ffi-capture").await?;
        let input = session.begin_attachment_input()?;
        let pending = input.pending();
        input.write(b"independent composer file".to_vec()).await?;
        input.finish().await?;
        let tile = pending.wait().await?;
        let payload = FfiOutgoingMessage {
            content: "native captured composition".into(),
            reply_to: None,
            embeds: Vec::new(),
            gif: None,
            emoji: Vec::new(),
            attachments: vec![FfiOutgoingAttachment {
                filename: "capture.bin".into(),
                payload: FfiAttachmentPayload::Staged { file: tile.clone() },
                edit: default_attachment_edit(),
                spoiler: false,
            }],
        };
        let composer = session.composer(&channel)?;
        let save = composer.capture_save(
            1,
            FfiDraftBody {
                message: payload.clone(),
                mentions: Vec::new(),
            },
        )?;
        let local = sdk::Uuid::from_u128(201);
        let submission = composer.capture(2, &local.to_string(), payload, 0)?;
        // This is the exact operation a disposed native tile performs after the editor clears.
        tile.release();
        pending.release();
        drop(input);
        assert!(matches!(tile.size_bytes(), Err(FfiError::Closed)));
        save.save(0).await?;
        let restored_a = submission.snapshot()?;
        let restored_b = submission.snapshot()?;
        let FfiAttachmentPayload::Snapshot { file: first } = &restored_a.attachments[0].payload
        else {
            return Err("snapshot capability missing".into());
        };
        let FfiAttachmentPayload::Snapshot { file: second } = &restored_b.attachments[0].payload
        else {
            return Err("snapshot capability missing".into());
        };
        assert!(!Arc::ptr_eq(first, second));
        first.release();
        let independent = second.staged()?.ok_or("restoration source missing")?;
        assert_eq!(independent.size_bytes()?, 25);
        submission.admit().await?;
        submission.release();
        assert!(matches!(
            submission.admit().await,
            Err(FfiComposerError::Rejected {
                disposition: FfiAdmissionFailure::Reconcile,
                ..
            })
        ));
        assert!(matches!(submission.snapshot(), Err(FfiError::Closed)));
        operation_state(&session.inner.outgoing(), local, sdk::OperationState::Sent).await?;
        let upload = h
            .server()
            .take_received_upload()
            .await
            .ok_or("captured upload missing")?;
        assert_eq!(upload.files[0].size_bytes, 25);
        let counts = h.server().outgoing_request_counts().await;
        assert_eq!(
            counts.accepted, 1,
            "reusing a ticket cannot produce a second create"
        );
        let reader = session.open_staged(independent).await?;
        assert_eq!(reader.read(0, 64)?, b"independent composer file");
        reader.release();
        second.release();
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn loaded_draft_source_survives_a_newer_autosave_and_orphan_collection() -> TestResult {
    use crate::{
        attachment_edit::default_attachment_edit,
        outgoing_payload::{
            FfiAttachmentPayload, FfiDraftBody, FfiOperationKind, FfiOutgoingAttachment,
            FfiOutgoingMessage,
        },
    };
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-draft-owner")?;
    h.run(async {
        let (channel, channel_id) = text_channel(&h, &session, "ffi-draft-owner").await?;
        let input = session.begin_attachment_input()?;
        let pending = input.pending();
        input.write(b"loaded composition source".to_vec()).await?;
        input.finish().await?;
        let tile = pending.wait().await?;
        let outgoing = session.outgoing();
        outgoing
            .save_draft(
                channel.clone(),
                FfiDraftBody {
                    message: FfiOutgoingMessage {
                        content: "old draft captured for editing".into(),
                        reply_to: None,
                        embeds: Vec::new(),
                        gif: None,
                        emoji: Vec::new(),
                        attachments: vec![FfiOutgoingAttachment {
                            filename: "loaded.bin".into(),
                            payload: FfiAttachmentPayload::Staged { file: tile.clone() },
                            edit: default_attachment_edit(),
                            spoiler: false,
                        }],
                    },
                    mentions: Vec::new(),
                },
                0,
                None,
            )
            .await?;
        tile.release();
        pending.release();
        drop(input);
        let loaded = outgoing
            .draft(channel.clone())
            .await?
            .ok_or("loaded draft missing")?;
        let FfiAttachmentPayload::Snapshot { file } = &loaded.body.message.attachments[0].payload
        else {
            return Err("loaded draft did not retain original SDK capability".into());
        };
        let staged = file.staged()?.ok_or("loaded draft source missing")?;
        // Replacing the durable draft also collects files. Only the returned draft capability
        // can protect this source while a newer composition no longer references its bytes.
        replace_draft_and_collect(&session, channel_id).await?;
        let reader = session.open_staged(staged).await?;
        assert_eq!(reader.read(0, 64)?, b"loaded composition source");
        reader.release();
        let local = sdk::Uuid::from_u128(401);
        outgoing
            .enqueue(
                channel,
                local.to_string(),
                FfiOperationKind::Message {
                    message: loaded.body.message,
                },
                2,
            )
            .await?;
        operation_state(&session.inner.outgoing(), local, sdk::OperationState::Sent).await?;
        let upload = h
            .server()
            .take_received_upload()
            .await
            .ok_or("loaded draft upload missing")?;
        assert_eq!(upload.files[0].size_bytes, 25);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn a_ticket_settles_an_uncertain_or_abandoned_admission_by_its_local_id() -> TestResult {
    use crate::{
        composer::{FfiAdmissionFailure, FfiAdmissionOutcome, FfiComposerError},
        outgoing_payload::{FfiMessageTarget, FfiOutgoingMessage},
    };
    use std::{future::Future, task::Poll};
    let text = |content: &str, reply_to| FfiOutgoingMessage {
        content: content.into(),
        reply_to,
        embeds: Vec::new(),
        gif: None,
        emoji: Vec::new(),
        attachments: Vec::new(),
    };
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-reconcile")?;
    h.run(async {
        let (channel, _) = text_channel(&h, &session, "ffi-reconcile").await?;
        let composer = session.composer(&channel)?;
        // Refused inside the transaction: the error alone cannot say whether it was admitted.
        let orphan = FfiMessageTarget::Local {
            id: sdk::Uuid::from_u128(399).to_string(),
        };
        let refused = composer.capture(
            1,
            &sdk::Uuid::from_u128(301).to_string(),
            text("reply to nothing", Some(orphan)),
            0,
        )?;
        assert!(matches!(
            refused.admit().await,
            Err(FfiComposerError::Rejected {
                disposition: FfiAdmissionFailure::Reconcile,
                ..
            })
        ));
        assert_eq!(refused.reconcile().await?, FfiAdmissionOutcome::NotAdmitted);
        refused.release();
        assert!(
            refused.reconcile().await.is_err(),
            "released tickets prove nothing"
        );

        // The native caller stops waiting after the SDK took the admission.
        let local = sdk::Uuid::from_u128(302);
        let abandoned = composer.capture(2, &local.to_string(), text("abandoned", None), 0)?;
        let mut admit = Box::pin(abandoned.admit());
        std::future::poll_fn(|cx| {
            let _ = admit.as_mut().poll(cx);
            Poll::Ready(())
        })
        .await;
        drop(admit);
        assert_eq!(abandoned.reconcile().await?, FfiAdmissionOutcome::Admitted);
        operation_state(&session.inner.outgoing(), local, sdk::OperationState::Sent).await?;
        abandoned.release();
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn direct_enqueue_failures_settle_through_the_outbox_by_local_id() -> TestResult {
    use crate::{
        composer::FfiAdmissionOutcome,
        outgoing_payload::{FfiOperationKind, FfiOutgoingMessage},
    };
    let message = |content: &str| FfiOperationKind::Message {
        message: FfiOutgoingMessage {
            content: content.into(),
            reply_to: None,
            embeds: Vec::new(),
            gif: None,
            emoji: Vec::new(),
            attachments: Vec::new(),
        },
    };
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-enqueue")?;
    h.run(async {
        let (channel, _) = text_channel(&h, &session, "ffi-enqueue").await?;
        let outgoing = session.outgoing();
        let local = sdk::Uuid::from_u128(401).to_string();
        outgoing
            .enqueue(channel.clone(), local.clone(), message("queued"), 0)
            .await?;
        // A reused identity fails, but the outbox holds it: settled as admitted, never restored.
        assert!(
            outgoing
                .enqueue(channel.clone(), local.clone(), message("again"), 1)
                .await
                .is_err()
        );
        assert_eq!(
            outgoing.reconcile_admission(local).await?,
            FfiAdmissionOutcome::Admitted
        );
        let unused = sdk::Uuid::from_u128(402).to_string();
        assert_eq!(
            outgoing.reconcile_admission(unused).await?,
            FfiAdmissionOutcome::NotAdmitted
        );
        assert!(
            outgoing
                .reconcile_admission("not-a-uuid".into())
                .await
                .is_err()
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}
