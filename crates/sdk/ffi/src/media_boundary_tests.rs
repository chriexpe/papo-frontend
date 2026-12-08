//! Ownership, cancellation and exact-attempt tests for production media bindings.
use crate::{
    attachments::FfiStagingOutcome,
    call_errors::{FfiCallError, FfiCallPhase},
    call_native::FfiVideoDestination,
    call_settings::default_call_settings,
    calls::FfiCall,
    error::FfiError,
    staging_error::FfiStagingError,
    test_support::{Harness, TestResult},
};
use papo_sdk_ui::sdk;
use std::{io::Read, sync::Arc, task::Poll};
use uniffi::FfiConverterArc;

#[test]
fn only_explicit_source_finish_can_publish_a_complete_staged_file() -> TestResult {
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-source")?;
    h.run(async {
        let input = session.begin_attachment_input()?;
        let pending = input.pending();
        input.write(b"complete encoded bytes".to_vec()).await?;
        input.finish().await?;
        input.cancel(); // A spent producer cannot revoke the complete admitted source.
        drop(input);
        let staged = pending.wait().await?;
        assert_eq!(staged.size_bytes()?, 22);
        let reader = session.open_staged(Arc::clone(&staged)).await?;
        assert_eq!(reader.read(0, 64)?, b"complete encoded bytes");
        reader.release();
        assert!(matches!(
            reader.read(0, 1),
            Err(crate::outgoing_errors::FfiOutgoingError::Boundary {
                cause: FfiError::Closed
            })
        ));
        let unfinished = session.begin_attachment_input()?;
        let rejected = unfinished.pending();
        unfinished.write(b"truncated".to_vec()).await?;
        drop(unfinished);
        assert!(
            rejected.wait().await.is_err(),
            "abandoned source must not stage a truncated file"
        );
        assert!(matches!(
            rejected.outcome()?,
            Some(FfiStagingOutcome::Failed { .. })
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn weak_pending_wait_does_not_prevent_release_and_admitted_capture_keeps_its_pin() -> TestResult {
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-ownership")?;
    h.run(async {
        let input = session.begin_attachment_input()?;
        let pending = input.pending();
        let waiting = pending.wait();
        tokio::pin!(waiting);
        assert!(matches!(futures_util::poll!(&mut waiting), Poll::Pending));
        pending.release();
        assert!(matches!(
            waiting.await,
            Err(FfiStagingError::Boundary {
                cause: FfiError::Closed
            })
        ));
        input.cancel();
        drop(input);
        let input = session.begin_attachment_input()?;
        let pending = input.pending();
        input.write(b"owned".to_vec()).await?;
        input.finish().await?;
        let staged = pending.wait().await?;
        let admitted = staged.capture()?;
        staged.release();
        assert!(matches!(staged.capture(), Err(FfiError::Closed)));
        let mut file = session.inner.outgoing().open_staged(&admitted).await?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"owned");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn removing_an_account_interrupts_its_idle_provider_queue() -> TestResult {
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-remove")?;
    let input = session.begin_attachment_input()?;
    let pending = input.pending();
    h.run(async {
        // Input deliberately stays alive without finishing: native staging must observe its
        // SDK account stop instead of waiting for the producer or reporting successful EOF.
        h.client.remove_account(session.account()).await?;
        assert!(pending.wait().await.is_err());
        assert!(session.is_closed());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    input.cancel();
    Ok(())
}

async fn joined(call: &FfiCall) -> TestResult {
    let observation = call.subscribe();
    while let Some(snapshot) = observation.next().await? {
        if matches!(
            snapshot.phase,
            FfiCallPhase::Joined | FfiCallPhase::Connected
        ) {
            observation.cancel();
            return Ok(());
        }
        if matches!(snapshot.phase, FfiCallPhase::Ended { .. }) {
            return Err("call ended before joined".into());
        }
    }
    Err("call observation ended".into())
}

#[test]
fn generated_native_call_handle_and_destination_keep_the_original_attempt() -> TestResult {
    let factory = Arc::new(sdk::FakeMediaFactory::new());
    let h = Harness::open(sdk::ClientConfig {
        media_engine: Some(factory),
        ..sdk::ClientConfig::default()
    })?;
    let session = h.login("ffi-call-owner")?;
    let channel = h.channel(&session)?;
    h.run(async {
        let first = session.join_call(channel.clone(), default_call_settings())?;
        joined(&first).await?;
        let transferred = <FfiCall as FfiConverterArc<crate::UniFfiTag>>::lower(Arc::clone(&first));
        let native = <FfiCall as FfiConverterArc<crate::UniFfiTag>>::try_lift(transferred)?;
        assert!(
            Arc::ptr_eq(&native, &first),
            "JNI consumes the generated object, not a looked-up replacement"
        );
        let old_target = Arc::new(sdk::FakeVideoDestination::new(
            sdk::VideoDestinationId::from_raw(81),
        ));
        let (drained, receiver) = tokio::sync::watch::channel(false);
        let old =
            FfiVideoDestination::for_call(old_target.clone(), native.native_handle(), receiver);
        first.bind_local_preview(Arc::clone(&old))?;
        let second = session.join_call(channel, default_call_settings())?;
        joined(&second).await?;
        assert_ne!(first.attempt(), second.attempt());
        assert!(matches!(native.set_muted(false), Err(FfiCallError::Ended)));
        assert!(matches!(
            second.bind_local_preview(Arc::clone(&old)),
            Err(FfiCallError::Ended)
        ));
        let new_target = Arc::new(sdk::FakeVideoDestination::new(
            sdk::VideoDestinationId::from_raw(82),
        ));
        let (_new_drained, new_receiver) = tokio::sync::watch::channel(false);
        let new =
            FfiVideoDestination::for_call(new_target.clone(), second.native_handle(), new_receiver);
        second.bind_local_preview(Arc::clone(&new))?;
        old.release();
        assert_eq!(second.snapshot().local_preview, Some(82));
        let release = old.wait_released();
        tokio::pin!(release);
        assert!(
            matches!(futures_util::poll!(&mut release), Poll::Pending),
            "revoke is not native drain"
        );
        drained.send_replace(true);
        release.await?;
        second.leave();
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    Ok(())
}

#[test]
fn prepared_attachment_roundtrip_retains_applied_bytes_and_rejects_a_changed_edit() -> TestResult {
    use crate::{attachment_edit::FfiTrimRange, outgoing_payload::FfiOutgoingAttachment};
    let h = Harness::open(sdk::ClientConfig::default())?;
    let session = h.login("ffi-prepared")?;
    h.run(async {
        let channel = h
            .server()
            .create_channel("ffi-prepared")
            .await?
            .id
            .ok_or("channel")?;
        let channel: sdk::Uuid = channel.parse()?;
        let mut resources = session.inner.subscribe_resources();
        while resources
            .borrow_and_update()
            .channels
            .get(channel)
            .is_none()
        {
            resources.changed().await?;
        }
        let queue = session.inner.outgoing();
        let original = queue
            .stage_attachment(std::io::Cursor::new(
                include_bytes!("../../core/src/av_containers/testdata/tagged.wav").as_slice(),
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

async fn operation_state(
    queue: &sdk::OutgoingService,
    id: sdk::Uuid,
    wanted: sdk::OperationState,
) -> TestResult<Arc<sdk::Operation>> {
    let mut changes = queue.subscribe().await?;
    loop {
        let value = changes
            .borrow_and_update()
            .operations
            .iter()
            .find(|value| value.id == id)
            .cloned();
        if let Some(value) = value {
            if value.state == wanted {
                return Ok(value);
            }
            if wanted == sdk::OperationState::Sent
                && matches!(
                    value.state,
                    sdk::OperationState::Failed | sdk::OperationState::Unknown
                )
            {
                return Err("outgoing failed instead of sending prepared bytes".into());
            }
        }
        changes.changed().await?;
    }
}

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
    let session = h.login("ffi-composer-capture")?;
    h.run(async {
        let channel = h
            .server()
            .create_channel("ffi-capture")
            .await?
            .id
            .ok_or("channel")?;
        let channel_id: sdk::Uuid = channel.parse()?;
        let mut resources = session.inner.subscribe_resources();
        while resources
            .borrow_and_update()
            .channels
            .get(channel_id)
            .is_none()
        {
            resources.changed().await?;
        }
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
        let composer = session.composer(channel)?;
        let save = composer.capture_save(
            1,
            FfiDraftBody {
                message: payload.clone(),
                mentions: Vec::new(),
            },
        )?;
        let local = sdk::Uuid::from_u128(201);
        let submission = composer.capture(2, local.to_string(), payload, 0)?;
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
        let channel = h
            .server()
            .create_channel("ffi-projection-owner")
            .await?
            .id
            .ok_or("channel")?;
        let channel_id: sdk::Uuid = channel.parse()?;
        let mut resources = session.inner.subscribe_resources();
        while resources
            .borrow_and_update()
            .channels
            .get(channel_id)
            .is_none()
        {
            resources.changed().await?;
        }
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
                cause: FfiError::InvalidInput | FfiError::Unsupported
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
        session
            .inner
            .outgoing()
            .save_draft(
                channel_id,
                sdk::DraftBody::default(),
                sdk::UnixMicros(1),
                None,
            )
            .await?;
        let mut file = session.inner.outgoing().open_staged(held_source).await?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"explicit preview owner");
        assert_eq!(h.server().outgoing_request_counts().await.accepted, 1);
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
        let channel = h
            .server()
            .create_channel("ffi-draft-owner")
            .await?
            .id
            .ok_or("channel")?;
        let channel_id: sdk::Uuid = channel.parse()?;
        let mut resources = session.inner.subscribe_resources();
        while resources
            .borrow_and_update()
            .channels
            .get(channel_id)
            .is_none()
        {
            resources.changed().await?;
        }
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
        session
            .inner
            .outgoing()
            .save_draft(
                channel_id,
                sdk::DraftBody::default(),
                sdk::UnixMicros(1),
                None,
            )
            .await?;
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
