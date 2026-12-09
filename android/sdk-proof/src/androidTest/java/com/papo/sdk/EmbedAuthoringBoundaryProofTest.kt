package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiDraftBody
import com.papo.sdk.generated.FfiEmbedEditException
import com.papo.sdk.generated.FfiEmbedEditMedia
import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.FfiMessage
import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOperation
import com.papo.sdk.generated.FfiOperationKind
import com.papo.sdk.generated.FfiOperationState
import com.papo.sdk.generated.FfiOutgoing
import com.papo.sdk.generated.FfiOutgoingMessage
import com.papo.sdk.generated.FfiProofEmbedAuthoring
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiTimeZone
import com.papo.sdk.generated.FfiTimelineConfig
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineOpen
import java.util.UUID
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Real original-message projection and ordinary outgoing owners, without a Kotlin embed parser. */
@RunWith(AndroidJUnit4::class)
class EmbedAuthoringBoundaryProofTest {
    @Test(timeout = 60000)
    fun orderedOptionalInputsSurviveAtomicComposerAdmissionAndLaterNativeEdits() = runBlocking {
        withProductionProof {
            val (session, channel, original) =
                original(FfiProofServer.PRIMARY, FfiProofEmbedAuthoring.EDITABLE)
            val inputs = original.editableCustomEmbeds()
            assertEquals(listOf("first custom", "second custom"), inputs.map { it.title })
            assertEquals("", inputs.first().description)
            assertNull(inputs.last().description)
            assertEquals("author", inputs.first().author?.name)
            assertNull(inputs.first().author?.iconUrl)
            assertEquals("", inputs.first().footer?.text)
            val fields = checkNotNull(inputs.first().fields)
            assertEquals(listOf("first", "second"), fields.map { it.name })
            assertEquals(listOf("value", ""), fields.map { it.value })
            assertEquals(true, fields.first().inline)
            assertNull(fields.last().inline)
            assertEquals(emptyList<Any>(), inputs.last().fields)

            val composer = own(session.composer(channel))
            val payload = message(inputs)
            composer.save(1uL, FfiDraftBody(payload, emptyList()), 1)
            val localId = UUID.randomUUID().toString()
            val capture = own(composer.capture(2uL, localId, payload, 2)) { it.release() }
            val newer = message(listOf(inputs.first().copy(title = "new native edit")))
            composer.save(3uL, FfiDraftBody(newer, emptyList()), 3)
            val hold = own(proof.holdSend(FfiProofServer.PRIMARY, 0u)) { it.release() }
            capture.admit()
            composer.save(1uL, FfiDraftBody(payload, emptyList()), 1)
            withTimeout(10000) { hold.waitStarted() }
            assertEquals(inputs, capture.snapshot().embeds)
            assertEquals("new native edit", composer.load()?.body?.message?.embeds?.single()?.title)
            val outgoing = own(session.outgoing())
            val observer = own(outgoing.observe()) { it.cancel() }
            val image = withTimeout(10000) { checkNotNull(observer.next()) }
            image.operations.forEach { it.message?.let { value -> own(value) } }
            val operation = image.operations.single { it.id == localId }
            assertEquals(inputs, (operation.kind as FfiOperationKind.Message).message.embeds)
            assertEquals(1uL, proof.requestCounts(FfiProofServer.PRIMARY).outgoingRequests)
            retire(observer)
            hold.release()
            assertEquals(FfiOperationState.SENT, sent(outgoing, localId).state)
            assertEquals("new native edit", composer.load()?.body?.message?.embeds?.single()?.title)
        }
    }

    @Test(timeout = 60000)
    fun protectedMixedListsRefuseWhollyWhileTextOnlyAndEmptyEditsStayDistinct() = runBlocking {
        withProductionProof {
            val scenarios =
                listOf(
                    Triple(
                        FfiProofServer.PRIMARY,
                        FfiProofEmbedAuthoring.PROTECTED_IMAGE,
                        FfiEmbedEditMedia.IMAGE,
                    ),
                    Triple(
                        FfiProofServer.SECONDARY,
                        FfiProofEmbedAuthoring.PROTECTED_AUTHOR,
                        FfiEmbedEditMedia.AUTHOR_ICON,
                    ),
                )
            for ((server, scenario, media) in scenarios) {
                val (session, channel, original) = original(server, scenario)
                val initial = original.snapshot()
                val failure = runCatching { original.editableCustomEmbeds() }.exceptionOrNull()
                assertTrue(failure is FfiEmbedEditException.ProtectedMedia)
                failure as FfiEmbedEditException.ProtectedMedia
                assertEquals(1uL, failure.embedIndex)
                assertEquals(media, failure.media)
                val outgoing = own(session.outgoing())
                val target = FfiMessageTarget.Remote(checkNotNull(initial.id))
                val textEdit = UUID.randomUUID().toString()
                outgoing.enqueue(
                    channel,
                    textEdit,
                    FfiOperationKind.Edit(target, "text-only", null),
                    1,
                )
                val retained = checkNotNull(sent(outgoing, textEdit).message).snapshot()
                assertEquals("text-only", retained.content)
                assertEquals(initial.embeds, retained.embeds)

                val clearEdit = UUID.randomUUID().toString()
                outgoing.enqueue(
                    channel,
                    clearEdit,
                    FfiOperationKind.Edit(target, "explicit clear", emptyList()),
                    2,
                )
                val cleared = checkNotNull(sent(outgoing, clearEdit).message).snapshot()
                assertEquals("explicit clear", cleared.content)
                assertTrue(cleared.embeds.isNullOrEmpty())
                // The immutable original is not retargeted to either acknowledged replacement.
                assertEquals(initial.embeds, original.snapshot().embeds)
                assertTrue(
                    runCatching { original.editableCustomEmbeds() }.exceptionOrNull()
                        is FfiEmbedEditException.ProtectedMedia
                )
                assertEquals(2uL, proof.requestCounts(server).outgoingRequests)
            }
        }
    }

    private suspend fun ProductionProofScope.original(
        server: FfiProofServer,
        scenario: FfiProofEmbedAuthoring,
    ): Triple<FfiSession, String, FfiMessage> {
        val messageId = proof.prepareEmbedAuthoring(server, 0u, scenario)
        val session = own(proof.login(server))
        val channel = proof.channelIds(server).first()
        awaitInitialHistoryCatchup(session, "embed authoring fixture setup")
        val timeline =
            own(
                session.openTimeline(
                    channel,
                    FfiTimelineOpen.Live,
                    FfiTimelineConfig(100u, 8u, FfiTimeZone.Fixed(0)),
                )
            ) {
                it.release()
            }
        val observer = own(timeline.subscribe()) { it.cancel() }
        val image = observer.snapshot()
        own(image.stamp)
        val rows = image.items.filterIsInstance<FfiTimelineItem.Message>()
        rows.forEach {
            own(it.message)
            own(it.content)
        }
        val message = rows.single { it.id == messageId }.message
        retire(observer)
        retire(timeline)
        return Triple(session, channel, message)
    }

    private suspend fun ProductionProofScope.sent(outgoing: FfiOutgoing, id: String): FfiOperation {
        val observer = own(outgoing.observe()) { it.cancel() }
        try {
            return withTimeout(10000) {
                var result: FfiOperation? = null
                while (result == null) {
                    val image = checkNotNull(observer.next())
                    image.operations.forEach { it.message?.let { value -> own(value) } }
                    val row = image.operations.singleOrNull { it.id == id }
                    if (row != null) {
                        when (row.state) {
                            FfiOperationState.FAILED,
                            FfiOperationState.UNKNOWN ->
                                throw AssertionError(
                                    "embed authoring operation ended as ${row.state}: ${row.failure}"
                                )
                            FfiOperationState.SENT -> result = row
                            else -> Unit
                        }
                    }
                }
                result
            }
        } finally {
            retire(observer)
        }
    }

    private fun message(embeds: List<FfiEmbedInput>) =
        FfiOutgoingMessage(
            "authored from the original revision",
            null,
            embeds,
            emptyList(),
            null,
            emptyList(),
        )
}
