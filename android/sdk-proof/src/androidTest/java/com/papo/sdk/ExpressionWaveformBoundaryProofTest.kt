package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiEmojiCatalogUpdate
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiExpressionException
import com.papo.sdk.generated.FfiExpressionId
import com.papo.sdk.generated.FfiExpressionLibrary
import com.papo.sdk.generated.FfiExpressionSubscription
import com.papo.sdk.generated.FfiExpressionUpdate
import com.papo.sdk.generated.FfiGif
import com.papo.sdk.generated.FfiLocalDateTime
import com.papo.sdk.generated.FfiMediaBounds
import com.papo.sdk.generated.FfiMediaSize
import com.papo.sdk.generated.FfiNoiseSuppressionLevel
import com.papo.sdk.generated.FfiPreparationState
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiRecorderSettings
import com.papo.sdk.generated.FfiRecordingException
import com.papo.sdk.generated.FfiRecordingRequest
import com.papo.sdk.generated.FfiSizeChoice
import com.papo.sdk.generated.FfiWaveformBuilder
import com.papo.sdk.generated.FfiWaveformCache
import com.papo.sdk.generated.defaultAttachmentEdit
import com.papo.sdk.generated.mediaBox
import com.papo.sdk.generated.searchUnicodeEmoji
import com.papo.sdk.generated.unicodeEmoji
import com.papo.sdk.generated.waveformLimits
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ExpressionWaveformBoundaryProofTest {
    @Test(timeout = 60000)
    fun expressionFavoritesRemainDurableAndAccountScopedWithoutInventingSentRecents() =
        runBlocking {
            withProductionProof {
                val first = own(proof.login(FfiProofServer.PRIMARY))
                val second = own(proof.login(FfiProofServer.SECONDARY))
                proof.waitOnline(first)
                proof.waitOnline(second)
                val account = first.account()
                val firstLibrary = own(first.observeExpressions()) { it.cancel() }
                val initial = (firstLibrary.snapshot() as FfiExpressionUpdate.Reset).value
                assertTrue(initial.favorites.isEmpty())
                val gif =
                    FfiGif(
                        "foreign-proof",
                        "https://example.invalid/original.gif",
                        "https://example.invalid/item",
                        "Original title",
                        320u,
                        180u,
                        "https://example.invalid/preview.gif",
                        160u,
                        90u,
                    )
                first.favoriteGif(gif, true)
                val saved = firstLibrary.awaitLibrary {
                    it.favorites.any { row -> row.id == FfiExpressionId.Gif(gif.id) }
                }
                assertEquals(gif, saved.favorites.single().gif)
                assertEquals(initial.recents, saved.recents)
                assertEquals(initial.emojiUsage, saved.emojiUsage)
                // snapshot() is the immutable image captured by subscription creation, so acquire
                // this second account's current image only after the first account's commit.
                val secondLibrary = own(second.observeExpressions()) { it.cancel() }
                assertTrue(
                    (secondLibrary.snapshot() as FfiExpressionUpdate.Reset)
                        .value
                        .favorites
                        .isEmpty()
                )
                val rejected = runCatching {
                    first.favoriteGif(gif.copy(url = "file:///not-a-provider"), true)
                }
                assertTrue(rejected.exceptionOrNull() is FfiExpressionException.InvalidData)

                val emojis = own(first.observeEmojiCatalog()) { it.cancel() }
                val update = withTimeout(10000) { checkNotNull(emojis.next()) }
                assertTrue(update is FfiEmojiCatalogUpdate.Ready)
                val catalog = own((update as FfiEmojiCatalogUpdate.Ready).catalog)
                assertEquals(account, catalog.snapshot().account)
                assertTrue(catalog.search("smile", 3u).size in 1..3)
                val parsed = own(catalog.parse("hello 🦀"))
                assertTrue(parsed.blocks().isNotEmpty())
                assertEquals("🦀", unicodeEmoji("🦀")?.glyph)
                assertTrue(searchUnicodeEmoji("smile", 2u).size in 1..2)
                assertTrue(catalog.quickReactions(emptyList(), 3u).size in 1..3)
                emojis.cancel()
                firstLibrary.cancel()
                assertNull(withTimeout(10000) { emojis.next() })
                assertNull(withTimeout(10000) { firstLibrary.next() })

                reopenClient()
                val restored = own(withTimeout(10000) { client.waitForSession(account) })
                proof.waitOnline(restored)
                val restoredLibrary = own(restored.observeExpressions()) { it.cancel() }
                val persisted = (restoredLibrary.snapshot() as FfiExpressionUpdate.Reset).value
                assertEquals(gif, persisted.favorites.single().gif)
                assertEquals(initial.recents, persisted.recents)
                restored.favoriteGif(gif, false)
                assertTrue(
                    restoredLibrary.awaitLibrary { it.favorites.isEmpty() }.favorites.isEmpty()
                )
            }
        }

    @Test(timeout = 60000)
    fun preparationRecorderAvailabilityAndBoundedWaveformUseTheSharedOwners() = runBlocking {
        withProductionProof {
            val first = own(proof.login(FfiProofServer.PRIMARY))
            val second = own(proof.login(FfiProofServer.SECONDARY))
            proof.waitOnline(first)
            val input = own(first.beginAttachmentInput()) { it.cancel() }
            val pending = own(input.pending()) { it.release() }
            input.write(byteArrayOf(1, 2, 3, 4))
            input.finish()
            val staged = own(withTimeout(10000) { pending.wait() }) { it.release() }
            // Shared Automatic sizing leaves a non-media source unchanged. It still runs the
            // real asynchronous preparation and source inspection under the SDK's runtime.
            val edits = defaultAttachmentEdit().copy(size = FfiSizeChoice.Automatic(true, 1024uL))
            val preparation = own(first.prepareAttachment(staged, edits)) { it.release() }
            val progress = own(preparation.subscribe()) { it.cancel() }
            assertTrue(preparation.isFor(staged, edits))
            val prepared = own(withTimeout(10000) { preparation.wait() }) { it.release() }
            assertEquals(staged.digestHex(), prepared.digestHex())
            assertEquals(4uL, prepared.sizeBytes())
            val terminal =
                withTimeout(10000) {
                    var update = checkNotNull(progress.next())
                    while (update is FfiPreparationState.Preparing) update =
                        checkNotNull(progress.next())
                    assertTrue(update is FfiPreparationState.Ready)
                    update as FfiPreparationState.Ready
                }
            own(terminal.staged) { it.release() }
            assertEquals(prepared.digestHex(), terminal.staged.digestHex())
            assertNull(withTimeout(10000) { progress.next() })
            preparation.release()
            staged.release()
            pending.release()
            assertEquals(4uL, prepared.sizeBytes())

            // This headless host has no microphone recorder port. The real SDK must preserve
            // that typed capability refusal; a fake successful recording would prove nothing.
            val request =
                FfiRecordingRequest(
                    FfiLocalDateTime(2026, 1u, 1u, 12u, 0u, 0u),
                    1024uL * 1024uL,
                    FfiRecorderSettings(100u, false, FfiNoiseSuppressionLevel.MODERATE),
                )
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            assertTrue(
                runCatching { first.recordVoice(channel, request) }.exceptionOrNull()
                    is FfiRecordingException.Unavailable
            )
            val invalid = runCatching {
                first.recordVoice(
                    channel,
                    request.copy(startedLocal = request.startedLocal.copy(month = 13u)),
                )
            }
                .exceptionOrNull()
            assertTrue(invalid is FfiRecordingException.Boundary)
            assertTrue(
                (invalid as FfiRecordingException.Boundary).reason is FfiException.InvalidInput
            )

            val limits = waveformLimits()
            assertTrue(limits.maxBatchSamples > 0uL)
            val builder = own(FfiWaveformBuilder(2u, 8uL)) { it.release() }
            val cache = own(FfiWaveformCache())
            val attachment = "10000000-0000-4000-8000-000000000001"
            builder.push(List(8) { if (it % 2 == 0) 0.25f else -0.25f })
            val partial = own(builder.snapshot())
            val partialBars = partial.bars(8u)
            assertFalse(partialBars.complete)
            assertTrue(partialBars.levels.any { it == null })
            cache.insert(first.account(), attachment, partial)
            assertTrue(cache.isEmpty())
            assertTrue(
                runCatching { builder.push(listOf(0f, 0f, 0f)) }.exceptionOrNull()
                    is FfiException.InvalidInput
            )
            val oversized = List(limits.maxBatchSamples.toInt() + 2) { 0f }
            assertTrue(
                runCatching { builder.push(oversized) }.exceptionOrNull()
                    is FfiException.InvalidInput
            )
            builder.push(listOf(1f, -1f, Float.NaN, Float.POSITIVE_INFINITY, 0f, 0f, 0.5f, -0.5f))
            val finished = own(builder.finish())
            val bars = finished.bars(8u)
            assertTrue(bars.complete)
            assertEquals(8, bars.levels.size)
            assertTrue(bars.levels.all { it != null && it.isFinite() && it in 0f..1f })
            assertTrue(
                runCatching { builder.push(emptyList()) }.exceptionOrNull() is FfiException.Closed
            )
            assertTrue(
                runCatching { finished.bars(limits.maxOutputBars.toUInt() + 1u) }.exceptionOrNull()
                    is FfiException.InvalidInput
            )
            cache.insert(first.account(), attachment, finished)
            assertEquals(1uL, cache.len())
            assertNull(cache.get(second.account(), attachment))
            val cached = own(checkNotNull(cache.get(first.account(), attachment)))
            assertEquals(bars, cached.bars(8u))
            cache.forgetAccount(first.account())
            assertTrue(cache.isEmpty())
            assertEquals(
                bars,
                cached.bars(8u),
            ) // The viewer's immutable image survives LRU removal.

            val box = mediaBox(FfiMediaSize.Exact(800u, 400u), FfiMediaBounds(300f, 200f))
            assertEquals(300f, box.widthPt, 0.001f)
            assertEquals(150f, box.heightPt, 0.001f)
            assertTrue(
                runCatching { mediaBox(FfiMediaSize.Shape(0u, 1u), FfiMediaBounds(300f, 200f)) }
                    .exceptionOrNull() is FfiException.InvalidInput
            )
        }
    }

    private suspend fun FfiExpressionSubscription.awaitLibrary(
        matches: (FfiExpressionLibrary) -> Boolean
    ): FfiExpressionLibrary =
        withTimeout(10000) {
            var update = snapshot()
            assertTrue(update is FfiExpressionUpdate.Reset)
            var value = (update as FfiExpressionUpdate.Reset).value
            while (!matches(value)) {
                update = checkNotNull(next())
                assertTrue(update is FfiExpressionUpdate.Reset)
                value = (update as FfiExpressionUpdate.Reset).value
            }
            value
        }
}
