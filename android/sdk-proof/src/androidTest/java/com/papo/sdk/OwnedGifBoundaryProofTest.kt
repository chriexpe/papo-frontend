package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiAttachmentPayload
import com.papo.sdk.generated.FfiDraftBody
import com.papo.sdk.generated.FfiExpressionId
import com.papo.sdk.generated.FfiExpressionLibrary
import com.papo.sdk.generated.FfiExpressionUpdate
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiOperationState
import com.papo.sdk.generated.FfiOutgoing
import com.papo.sdk.generated.FfiOutgoingAttachment
import com.papo.sdk.generated.FfiOutgoingMessage
import com.papo.sdk.generated.FfiOwnedGif
import com.papo.sdk.generated.FfiOwnedGifException
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiRetryDecision
import com.papo.sdk.generated.FfiSession
import java.util.UUID
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Generated consumers preserve owned bytes through the shared owners, without a Kotlin file cache.
 */
@RunWith(AndroidJUnit4::class)
class OwnedGifBoundaryProofTest {
    @Test(timeout = 60000)
    fun uploadAndRelayFavoritesStayAccountScopedAfterOriginalLossClearAndRestart() = runBlocking {
        withProductionProof {
            val first = own(proof.login(FfiProofServer.PRIMARY))
            val second = own(proof.login(FfiProofServer.SECONDARY))
            proof.waitOnline(first)
            proof.waitOnline(second)
            val account = first.account()
            val saved = mutableListOf<Pair<FfiOwnedGif, Int>>()
            for ((relay, tint) in listOf(false to 7, true to 8)) {
                val source = proof.ownedGifSource(FfiProofServer.PRIMARY, relay, tint.toUByte())
                val gif = first.acquireOwnedGif(source, "original-$tint.gif")
                assertEquals(35uL, gif.sizeBytes)
                assertEquals(1u, gif.width)
                assertEquals(1u, gif.height)
                assertFalse(gif.animated)
                val rejected = runCatching { second.selectOwnedGif(gif.id) }.exceptionOrNull()
                assertTrue(rejected is FfiOwnedGifException.Unavailable)
                proof.denyOwnedGifSource(FfiProofServer.PRIMARY, source)
                saved.add(gif to tint)
            }
            first.clearMediaCache()
            client.trimDisk()
            for ((gif, tint) in saved) assertOwnedBytes(first, gif, tint)
            val original = library(first)
            assertEquals(
                saved.map { it.first.id }.toSet(),
                original.favorites.map { (it.id as FfiExpressionId.OwnedGif).id }.toSet(),
            )
            assertTrue(original.recents.isEmpty())
            assertTrue(library(second).favorites.isEmpty())

            reopenClient()
            val restored = own(client.waitForSession(account))
            proof.waitOnline(restored)
            restored.clearMediaCache()
            val current = library(restored)
            assertEquals(
                saved.map { it.first }.toSet(),
                current.favorites.map { it.ownedGif }.toSet(),
            )
            for ((gif, tint) in saved) assertOwnedBytes(restored, gif, tint)
        }
    }

    @Test(timeout = 60000)
    fun selectionHandoffSurvivesUnfavoriteUnknownAndRestartBeforeConfirmedRecent() = runBlocking {
        withProductionProof {
            val server = FfiProofServer.PRIMARY
            val session = own(proof.login(server))
            proof.waitOnline(session)
            val account = session.account()
            val channel = proof.channelIds(server).first()
            val source = proof.ownedGifSource(server, false, 9u)
            val gif = session.acquireOwnedGif(source, "captured.gif")
            val selected =
                session.selectOwnedGif(gif.id).copy(filename = "renamed.gif", spoiler = true)
            val sourceOwner =
                own((selected.payload as FfiAttachmentPayload.Snapshot).file) { it.release() }
            assertTrue(library(session).recents.isEmpty())
            val outgoing = own(session.outgoing())
            val revision =
                outgoing.saveDraft(channel, FfiDraftBody(message(selected), emptyList()), 1, 0uL)
            retire(sourceOwner)
            session.favoriteOwnedGif(gif.id, false)
            proof.denyOwnedGifSource(server, source)
            session.clearMediaCache()
            val localId = UUID.randomUUID().toString()
            proof.failNextOwnedGifSend(server)
            outgoing.enqueueDraft(channel, localId, revision, 2)
            awaitState(outgoing, localId, FfiOperationState.UNKNOWN)
            assertTrue(library(session).recents.isEmpty())
            assertOwnedBytes(session, gif, 9)

            reopenClient()
            val restored = own(client.waitForSession(account))
            proof.waitOnline(restored)
            val resumed = own(restored.outgoing())
            awaitState(resumed, localId, FfiOperationState.UNKNOWN)
            assertEquals(1uL, proof.requestCounts(server).outgoingRequests)
            assertTrue(library(restored).favorites.isEmpty())
            assertTrue(library(restored).recents.isEmpty())
            val draft = checkNotNull(resumed.draft(channel))
            try {
                val attachment = draft.body.message.attachments.single()
                assertEquals("renamed.gif", attachment.filename)
                assertTrue(attachment.spoiler)
                val snapshot = (attachment.payload as FfiAttachmentPayload.Snapshot).file
                val staged = own(checkNotNull(snapshot.staged())) { it.release() }
                val reader = own(restored.openStaged(staged)) { it.release() }
                assertArrayEquals(expectedGif(9), reader.read(0uL, 64u))
                retire(reader)
                retire(staged)
            } finally {
                draft.body.message.releaseAttachmentSources()
            }
            resumed.retry(localId, FfiRetryDecision.ACCEPT_POSSIBLE_DUPLICATE)
            awaitState(resumed, localId, FfiOperationState.SENT)
            val cleared = checkNotNull(resumed.draft(channel))
            try {
                assertTrue(cleared.body.message.attachments.isEmpty())
            } finally {
                cleared.body.message.releaseAttachmentSources()
            }
            resumed.discard(localId)
            restored.clearMediaCache()
            val recent = library(restored).recents.single()
            assertEquals(FfiExpressionId.OwnedGif(gif.id), recent.id)
            assertEquals(gif, recent.ownedGif)
            assertOwnedBytes(restored, gif, 9)
            assertEquals(2uL, proof.requestCounts(server).outgoingRequests)
        }
    }

    private suspend fun ProductionProofScope.library(session: FfiSession): FfiExpressionLibrary {
        val subscription = own(session.observeExpressions()) { it.cancel() }
        try {
            return (subscription.snapshot() as FfiExpressionUpdate.Reset).value
        } finally {
            retire(subscription)
        }
    }

    private suspend fun ProductionProofScope.awaitState(
        outgoing: FfiOutgoing,
        id: String,
        state: FfiOperationState,
    ) {
        val subscription = own(outgoing.observe()) { it.cancel() }
        try {
            withTimeout(10000) {
                while (true) {
                    val snapshot = checkNotNull(subscription.next())
                    snapshot.operations.forEach { it.message?.let { message -> own(message) } }
                    if (snapshot.operations.any { it.id == id && it.state == state })
                        return@withTimeout
                }
            }
        } finally {
            retire(subscription)
        }
    }

    private suspend fun ProductionProofScope.assertOwnedBytes(
        session: FfiSession,
        gif: FfiOwnedGif,
        tint: Int,
    ) {
        val stream = own(session.mediaStream(FfiMediaSource.OwnedGif(gif.id))) { it.release() }
        try {
            val actual = mutableListOf<Byte>()
            while (actual.size < 35) {
                val chunk = stream.read(actual.size.toULong(), 7u)
                assertTrue(chunk.isNotEmpty() && chunk.size <= 7)
                actual.addAll(chunk.toList())
            }
            assertArrayEquals(expectedGif(tint), actual.toByteArray())
        } finally {
            retire(stream)
        }
    }

    private fun message(attachment: FfiOutgoingAttachment) =
        FfiOutgoingMessage(
            content = "",
            replyTo = null,
            embeds = emptyList(),
            attachments = listOf(attachment),
            gif = null,
            emoji = emptyList(),
        )

    private fun expectedGif(tint: Int) =
        byteArrayOf(
            71,
            73,
            70,
            56,
            57,
            97,
            1,
            0,
            1,
            0,
            -128,
            0,
            0,
            tint.toByte(),
            0,
            0,
            -1,
            -1,
            -1,
            44,
            0,
            0,
            0,
            0,
            1,
            0,
            1,
            0,
            0,
            2,
            2,
            68,
            1,
            0,
            59,
        )
}
