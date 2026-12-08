package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiComposer
import com.papo.sdk.generated.FfiDraftBody
import com.papo.sdk.generated.FfiOutgoingMessage
import com.papo.sdk.generated.FfiProofServer
import java.util.UUID
import kotlinx.coroutines.Dispatchers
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
            val submitted = withContext(Dispatchers.Main) { editor.captureAndClear(UUID.randomUUID().toString(), 3) }
            assertEquals("", editor.value)
            val refused = withContext(Dispatchers.Main) { editor.admit(submitted) }
            assertTrue(refused is ComposerAdmission.Refused)
            assertTrue((refused as ComposerAdmission.Refused).restored)
            assertEquals("submitted", editor.value)
            assertEquals("different durable revision", competing.load()?.body?.message?.content)

            val newer = withContext(Dispatchers.Main) {
                editor.captureAndClear(UUID.randomUUID().toString(), 4).also { editor.edit("new typing") }
            }
            val refusedAgain = withContext(Dispatchers.Main) { editor.admit(newer) }
            assertTrue(refusedAgain is ComposerAdmission.Refused)
            assertFalse((refusedAgain as ComposerAdmission.Refused).restored)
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
            val newerSave = withContext(Dispatchers.Main) {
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
            assertEquals("", editor.value)
            assertEquals(localId, duplicate.localId)
            assertEquals(1uL, proof.requestCounts(FfiProofServer.PRIMARY).outgoingRequests)
            hold.release()
        }
    }

    private fun editor(composer: FfiComposer, initial: String) =
        ComposerEditor(composer, initial, empty = { "" }, draft = ::body, message = ::message,
            restore = { original, _ -> original })

    private fun body(content: String) = FfiDraftBody(message(content), emptyList())

    private fun message(content: String) = FfiOutgoingMessage(
        content = content,
        replyTo = null,
        embeds = emptyList(),
        attachments = emptyList(),
        gif = null,
        emoji = emptyList(),
    )
}
