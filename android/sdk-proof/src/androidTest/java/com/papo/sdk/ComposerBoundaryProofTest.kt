package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiAttachmentPayload
import com.papo.sdk.generated.FfiComposer
import com.papo.sdk.generated.FfiDraftBody
import com.papo.sdk.generated.FfiOperationKind
import com.papo.sdk.generated.FfiOutgoingAttachment
import com.papo.sdk.generated.FfiOutgoingMessage
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.defaultAttachmentEdit
import java.util.UUID
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ComposerBoundaryProofTest {
    @Test(timeout = 60000)
    fun sdkStaleDraftRefusalRestoresOnlyTheUnchangedNativeEditor() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            val composer = own(session.composer(channel))
            val competing = own(session.composer(channel))
            val editor = editor(composer, "submitted")
            withContext(Dispatchers.Main) { editor.save(editor.captureSave(), 1) }
            competing.load()
            competing.save(1uL, body("different durable revision"), 2)
            val submitted =
                withContext(Dispatchers.Main) {
                    editor.captureAndClear(UUID.randomUUID().toString(), 3)
                }
            assertEquals("", editor.value)
            val refused = withContext(Dispatchers.Main) { editor.admit(submitted) }
            assertTrue(refused is ComposerAdmission.Refused)
            assertTrue((refused as ComposerAdmission.Refused).restored)
            assertTrue(submitted.isClosed)
            assertEquals("submitted", editor.value)
            assertEquals("different durable revision", competing.load()?.body?.message?.content)

            val newer =
                withContext(Dispatchers.Main) {
                    editor.captureAndClear(UUID.randomUUID().toString(), 4).also {
                        editor.edit("new typing")
                    }
                }
            val refusedAgain = withContext(Dispatchers.Main) { editor.admit(newer) }
            assertTrue(refusedAgain is ComposerAdmission.Refused)
            assertFalse((refusedAgain as ComposerAdmission.Refused).restored)
            assertFalse(newer.isClosed)
            assertEquals("submitted", newer.snapshot().content)
            newer.close()
            assertEquals("new typing", editor.value)
            assertEquals(0uL, proof.requestCounts(FfiProofServer.PRIMARY).outgoingRequests)
        }
    }

    @Test(timeout = 60000)
    fun atomicSendAndLateAutosavePreserveNewTypingAndTheSingleOutgoingIdentity() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            val composer = own(session.composer(channel))
            val editor = editor(composer, "submitted")
            val oldSave = withContext(Dispatchers.Main) { editor.captureSave() }
            withContext(Dispatchers.Main) { editor.save(editor.captureSave(), 1) }
            val hold = own(proof.holdSend(FfiProofServer.PRIMARY, 0u)) { it.release() }
            val localId = UUID.randomUUID().toString()
            val submitted = withContext(Dispatchers.Main) { editor.captureAndClear(localId, 2) }
            val newerSave =
                withContext(Dispatchers.Main) {
                    editor.edit("new typing")
                    editor.captureSave()
                }
            // Deliberately land the newer save before the older send and autosave arrive.
            editor.save(newerSave, 3)
            val admitted = withContext(Dispatchers.Main) { editor.admit(submitted) }
            assertEquals(ComposerAdmission.Admitted(localId), admitted)
            editor.save(oldSave, 1)
            assertEquals("new typing", editor.value)
            assertEquals("new typing", composer.load()?.body?.message?.content)
            withTimeout(10000) { hold.waitStarted() }
            val outgoing = own(session.outgoing())
            val changes = own(outgoing.observeChanges()) { it.cancel() }
            assertEquals(1, changes.snapshot().operations.count { it.id == localId })

            // A duplicate identity requires reconciliation; it must not restore the editor.
            val duplicate = withContext(Dispatchers.Main) { editor.captureAndClear(localId, 4) }
            val outcome = withContext(Dispatchers.Main) { editor.admit(duplicate) }
            assertTrue(outcome is ComposerAdmission.Reconcile)
            assertFalse(duplicate.isClosed)
            assertEquals("new typing", duplicate.snapshot().content)
            // The SDK settles it by identity: the outbox holds localId, so nothing comes back.
            val settled = withContext(Dispatchers.Main) { editor.reconcile(duplicate) }
            assertEquals(ComposerAdmission.Admitted(localId), settled)
            assertTrue(duplicate.isClosed)
            assertEquals("", editor.value)
            assertEquals(localId, duplicate.localId)
            assertEquals(1uL, proof.requestCounts(FfiProofServer.PRIMARY).outgoingRequests)
            hold.release()
        }
    }

    @Test(timeout = 60000)
    fun cancellationBeforeNativePollingKeepsTheCapturedPayloadUntilExplicitDiscard() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val composer = own(session.composer(proof.channelIds(FfiProofServer.PRIMARY).first()))
            val input = own(session.beginAttachmentInput()) { it.cancel() }
            val pending = own(input.pending()) { it.release() }
            input.write(byteArrayOf(1, 2, 3, 4))
            input.finish()
            val tile = own(withTimeout(10000) { pending.wait() }) { it.release() }
            val payload =
                message("captured before cancellation")
                    .copy(
                        attachments =
                            listOf(
                                FfiOutgoingAttachment(
                                    "capture.bin",
                                    FfiAttachmentPayload.Staged(tile),
                                    defaultAttachmentEdit(),
                                    false,
                                )
                            )
                    )
            val editor = attachmentEditor(composer, payload)
            val submission =
                own(
                    withContext(Dispatchers.Main) {
                        editor.captureAndClear(UUID.randomUUID().toString(), 1)
                    }
                )
            retire(tile)
            retire(pending)
            withContext(Dispatchers.Main) {
                coroutineScope {
                    val waiting =
                        launch(start = CoroutineStart.UNDISPATCHED) {
                            currentCoroutineContext().cancel()
                            editor.admit(submission)
                        }
                    waiting.join()
                    assertTrue(waiting.isCancelled)
                }
            }
            assertFalse(submission.isClosed)
            assertEquals("", editor.value.content)
            val recovered = submission.snapshot()
            assertEquals("captured before cancellation", recovered.content)
            val recoveredFile =
                own(
                    (recovered.attachments.single().payload as FfiAttachmentPayload.Snapshot).file
                ) {
                    it.release()
                }
            assertEquals(
                4uL,
                own(checkNotNull(recoveredFile.staged())) { it.release() }.sizeBytes(),
            )
            assertEquals(0uL, proof.requestCounts(FfiProofServer.PRIMARY).outgoingRequests)
            submission.close()
            assertTrue(submission.isClosed)
        }
    }

    @Test(timeout = 60000)
    fun synchronousCaptureSurvivesDisposedTilesAndRestoresIndependentNativePins() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            val input = own(session.beginAttachmentInput()) { it.cancel() }
            val pending = own(input.pending()) { it.release() }
            input.write(byteArrayOf(1, 2, 3, 4))
            input.finish()
            val tile = own(withTimeout(10000) { pending.wait() }) { it.release() }
            val submittedMessage =
                message("with attachment")
                    .copy(
                        attachments =
                            listOf(
                                FfiOutgoingAttachment(
                                    "capture.bin",
                                    FfiAttachmentPayload.Staged(tile),
                                    defaultAttachmentEdit(),
                                    false,
                                )
                            )
                    )
            val composer = own(session.composer(channel))
            val competing = own(session.composer(channel))
            val editor = attachmentEditor(composer, submittedMessage)
            withContext(Dispatchers.Main) { editor.save(editor.captureSave(), 1) }
            competing.load()
            competing.save(1uL, body("different durable revision"), 2)
            val submission =
                withContext(Dispatchers.Main) {
                    editor.captureAndClear(UUID.randomUUID().toString(), 3)
                }
            // Native tile disposal happens before the first poll of async admission.
            retire(tile)
            retire(pending)
            val refused = withContext(Dispatchers.Main) { editor.admit(submission) }
            assertTrue(refused is ComposerAdmission.Refused && refused.restored)
            val restored =
                editor.value.attachments.single().payload as FfiAttachmentPayload.Snapshot
            val restoredFile = own(restored.file) { it.release() }
            val restoredSource = own(checkNotNull(restoredFile.staged())) { it.release() }
            assertEquals(4uL, restoredSource.sizeBytes())
            retire(restoredSource)

            val currentComposer = own(session.composer(channel))
            currentComposer.load()
            val freshEditor = attachmentEditor(currentComposer, editor.value)
            val hold = own(proof.holdSend(FfiProofServer.PRIMARY, 0u)) { it.release() }
            val localId = UUID.randomUUID().toString()
            val captured = withContext(Dispatchers.Main) { freshEditor.captureAndClear(localId, 4) }
            retire(restoredFile)
            val admitted = withContext(Dispatchers.Main) { freshEditor.admit(captured) }
            assertEquals(ComposerAdmission.Admitted(localId), admitted)
            withTimeout(10000) { hold.waitStarted() }
            val outgoing = own(session.outgoing())
            val observer = own(outgoing.observeChanges()) { it.cancel() }
            val row = observer.snapshot().operations.single { it.id == localId }
            val rowMessage = (row.kind as FfiOperationKind.Message).message
            assertTrue(rowMessage.attachments.single().payload is FfiAttachmentPayload.Observed)
            val explicitAttachment = outgoing.captureAttachment(localId, 0u)
            val explicitSource =
                own((explicitAttachment.payload as FfiAttachmentPayload.Snapshot).file) {
                    it.release()
                }
            val preview = own(checkNotNull(explicitSource.staged())) { it.release() }
            assertEquals(4uL, preview.sizeBytes())
            val state = OutgoingState()
            val image = OutgoingDelivery.Initial(observer.snapshot())
            withContext(Dispatchers.Main) {
                state.apply(image)
                state.close()
                state.close()
                state.apply(image)
                assertTrue(state.isClosed && state.operations.items.isEmpty())
            }
            hold.release()
        }
    }

    private fun editor(composer: FfiComposer, initial: String) =
        ComposerEditor(
            composer,
            initial,
            empty = { "" },
            draft = ::body,
            message = ::message,
            restore = { original, _ -> original },
        )

    private fun attachmentEditor(composer: FfiComposer, initial: FfiOutgoingMessage) =
        ComposerEditor(
            composer,
            initial,
            empty = { message("") },
            draft = { FfiDraftBody(it, emptyList()) },
            message = { it },
            restore = { _, captured -> captured },
        )

    private fun body(content: String) = FfiDraftBody(message(content), emptyList())

    private fun message(content: String) =
        FfiOutgoingMessage(
            content = content,
            replyTo = null,
            embeds = emptyList(),
            attachments = emptyList(),
            gif = null,
            emoji = emptyList(),
        )
}
