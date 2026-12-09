package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiBlock
import com.papo.sdk.generated.FfiDateOrder
import com.papo.sdk.generated.FfiDateWords
import com.papo.sdk.generated.FfiDetachedMessageUpdate
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiHistoryFailure
import com.papo.sdk.generated.FfiMessage
import com.papo.sdk.generated.FfiPairClosing
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiReadingPosition
import com.papo.sdk.generated.FfiSearchCalendar
import com.papo.sdk.generated.FfiSearchCount
import com.papo.sdk.generated.FfiSearchException
import com.papo.sdk.generated.FfiSearchScope
import com.papo.sdk.generated.FfiSelectionFormat
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiSnippet
import com.papo.sdk.generated.FfiTextChangeSource
import com.papo.sdk.generated.FfiTextRange
import com.papo.sdk.generated.FfiTimeZone
import com.papo.sdk.generated.FfiTimeline
import com.papo.sdk.generated.FfiTimelineConfig
import com.papo.sdk.generated.FfiTimelineException
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineOpen
import com.papo.sdk.generated.analyzeComposer
import com.papo.sdk.generated.encodeComposerMentions
import com.papo.sdk.generated.formatSelection
import com.papo.sdk.generated.parseMessageContent
import com.papo.sdk.generated.safeMessageLink
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ContentBoundaryProofTest {
    @Test(timeout = 60000)
    fun sharedContentAndComposerCoordinatesRoundTripThroughGeneratedKotlin() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            proofChannels(session, channel)
            val member = proofMembers(session).first { it.username == "member-00000" }
            val wire = "🦀 @mention(<@${member.id}>)"
            val decoded = session.decodeComposerMentions(wire)
            assertEquals("🦀 @member-00000", decoded.text)
            assertEquals(3uL, decoded.bindings.single().range.start)
            assertEquals(wire, encodeComposerMentions(decoded.text, decoded.bindings))
            val analysis =
                analyzeComposer(decoded.text, decoded.text.length.toULong(), decoded.bindings)
            assertTrue(analysis.preview.isNotEmpty())
            assertNull(analysis.mention)
            assertTrue(
                session.mentionSuggestions(channel, "member-00000").any {
                    it.username == member.username
                }
            )
            val brokenCaret = runCatching { analyzeComposer("🦀", 1uL, emptyList()) }
            assertTrue(brokenCaret.exceptionOrNull() is FfiException.InvalidInput)

            val formatted =
                formatSelection("🦀 olá", FfiTextRange(3uL, 6uL), FfiSelectionFormat.Bold)
            assertEquals("🦀 **olá**", formatted.text)
            assertEquals(
                "olá",
                formatted.text.substring(
                    formatted.selection.start.toInt(),
                    formatted.selection.end.toInt(),
                ),
            )
            val content =
                own(parseMessageContent("- one\n- two\n\n**safe** [link](https://example.invalid)"))
            assertEquals(
                2,
                content.blocks().filterIsInstance<FfiBlock.ListBlock>().single().items.size,
            )
            assertTrue(safeMessageLink("https://example.invalid"))
            assertFalse(safeMessageLink("javascript:alert(1)"))
            val pairs = own(FfiPairClosing())
            val paired = checkNotNull(pairs.change("", "`", 1uL, FfiTextChangeSource.TYPING))
            assertEquals("``", paired.text)
            assertEquals(1uL, paired.caretUtf16)
            pairs.reset()
            assertNull(pairs.skipCloser("``", 1uL))
        }
    }

    @Test(timeout = 60000)
    fun messageSourceOutlivesItsWindowWithoutChangingSavedReadingOrDiskAuthority() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            val timeline = openContentTimeline(session, channel)
            val observer = own(timeline.subscribe()) { it.cancel() }
            val image = observer.snapshot()
            own(image.stamp)
            val messages = image.items.filterIsInstance<FfiTimelineItem.Message>()
            messages.forEach {
                own(it.message)
                own(it.content)
            }
            val row = messages.first()
            assertEquals(row.id, row.message.snapshot().id)
            assertTrue(row.message.snippet(row.content) is FfiSnippet.Text)
            assertTrue(row.message.linkPreviews().isEmpty())
            assertNull(row.message.favoriteGif())
            val attention = session.messageAttention(row.message, row.reply)
            assertFalse(
                attention.mentionsYou || attention.mentionsEveryone || attention.repliesToYou
            )
            val presentation = session.messagePresentation(row.message, null)
            assertFalse(presentation.actions.edit)
            assertTrue(presentation.actions.reply)
            assertTrue(presentation.reactions.isEmpty())
            assertNewestUnavailable(timeline)

            val saved = FfiReadingPosition(row.id, 37)
            session.saveReadingPosition(channel, saved)
            assertEquals(saved, session.readingPosition(channel))
            val before = session.historyDiagnostics()
            assertTrue(before.pinnedChannels > 0uL)
            val source = own(timeline.observeSourceMessage(row.message)) { it.cancel() }
            // The retained row is the initial image; this SDK observer waits for replacements.
            timeline.release()
            assertNull(contentPhase("timeline observation release") { observer.next() })
            proof.editMessage(
                FfiProofServer.PRIMARY,
                row.id,
                "observed after the window was released",
            )
            val edited =
                contentPhase("timeline source replacement after window release") {
                    var value = own(checkNotNull(source.next()))
                    while (value.snapshot().content != "observed after the window was released") {
                        value = own(checkNotNull(source.next()))
                    }
                    value
                }
            assertEquals(row.id, edited.snapshot().id)
            assertEquals(saved, session.readingPosition(channel))
            assertNotNull(edited.snapshot().editedAt)
            source.cancel()
            assertNull(contentPhase("timeline source cancellation") { source.next() })
            session.saveReadingPosition(channel, null)
            assertNull(session.readingPosition(channel))
            val trimmed = session.trimHistory()
            assertTrue(trimmed.work.publications >= before.work.publications)
            val disk = own(client.observeDisk()) { it.cancel() }
            assertNotNull(contentPhase("initial disk observation") { disk.next() })
            val report = client.diskUsage()
            assertEquals(report.allocatedBytes, report.ordinaryBytes + report.outgoingBytes)
            assertTrue(report.stagingBytes <= report.outgoingBytes)
            val maintained = client.trimDisk()
            assertEquals(
                maintained.allocatedBytes,
                maintained.ordinaryBytes + maintained.outgoingBytes,
            )
            disk.cancel()
            assertNull(contentPhase("disk observation cancellation") { disk.next() })
        }
    }

    @Test(timeout = 60000)
    fun detachedSearchPagesAndHydrationKeepExactSurfaceAndAccountIdentity() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            proofChannels(session, channel)
            // Finish the fixture's initial history overlap before capturing a search hit.
            // Later generation or access changes still fail through the original typed result.
            val preparedGeneration =
                awaitInitialHistoryCatchup(session, "detached search fixture setup")
            val ids = proof.prepareSearch(FfiProofServer.PRIMARY, 0u, 101u)
            val search = own(session.openSearch()) { it.release() }
            val other = own(session.openSearch()) { it.release() }
            val calendar =
                FfiSearchCalendar("2026-01-01", FfiDateOrder.DAY_FIRST, FfiDateWords.ENGLISH)
            val raw = "🦀 during:today"
            val dated = own(search.read(raw, FfiSearchScope.Channel(channel), calendar))
            assertNull(dated.snapshot().problem)
            val date = dated.snapshot().filters.single()
            assertEquals(
                "during:",
                raw.substring(date.keywordRange.start.toInt(), date.keywordRange.end.toInt()),
            )
            assertTrue(dated.dateSuggestions(raw.length.toULong()).isNotEmpty())
            val draft =
                own(search.read("representative", FfiSearchScope.Channel(channel), calendar))
            assertNull(draft.snapshot().problem)
            val foreignDraft = runCatching { other.search(draft, FfiTimeZone.Fixed(0)) }
            assertTrue(foreignDraft.exceptionOrNull() is FfiSearchException.InvalidData)
            val status = own(search.subscribe()) { it.cancel() }
            val page =
                own(
                    contentPhase("first search page") { search.search(draft, FfiTimeZone.Fixed(0)) }
                )
            val results = own(page.results())
            val first = results.snapshot()
            first.items.forEach { own(it) }
            assertEquals(session.account(), first.account)
            assertEquals(100, first.items.size)
            assertTrue(first.count is FfiSearchCount.AtLeast)
            val cursor = own(checkNotNull(first.next))
            val continuation = own(contentPhase("search continuation") { search.page(cursor) })
            val appended = results.append(continuation)
            appended.items.forEach { own(it) }
            assertEquals(1, appended.items.size)
            assertEquals(101uL, (appended.count as FfiSearchCount.Exact).count)
            assertNull(appended.next)
            assertTrue(
                runCatching { results.append(continuation) }.exceptionOrNull()
                    is FfiSearchException.InvalidData
            )

            val hit = first.items.first()
            val target =
                try {
                    search.target(hit)
                } catch (failure: FfiSearchException) {
                    val evidence = runCatching { searchTargetEvidence(session, channel) }
                    val detail = evidence.getOrElse { "diagnosticRead=${it.javaClass.simpleName}" }
                    val diagnostic =
                        AssertionError(
                            "original search target: prepared=$preparedGeneration " +
                                "hit=${first.generation} $detail"
                        )
                    evidence.exceptionOrNull()?.let(diagnostic::addSuppressed)
                    failure.addSuppressed(diagnostic)
                    throw failure
                }
            assertEquals(session.account(), target.account)
            assertEquals(first.generation, target.generation)
            assertEquals(channel, target.channelId)
            assertEquals(ids.last(), target.messageId)
            assertTrue(
                runCatching { other.target(hit) }.exceptionOrNull()
                    is FfiSearchException.InvalidData
            )
            val detached = hit.snapshot()
            own(detached.message)
            own(detached.content)
            assertNull(detached.message.snapshot().attachments)
            val hydration = own(search.hydrate(hit)) { it.cancel() }
            val authority = own(hydration.source())
            val hydrated: FfiMessage =
                contentPhase("detached message hydration") {
                    var update = hydration.nextBatch()
                    while (update is FfiDetachedMessageUpdate.Pending) update =
                        hydration.nextBatch()
                    assertTrue(update is FfiDetachedMessageUpdate.Ready)
                    own((update as FfiDetachedMessageUpdate.Ready).message)
                }
            assertEquals(target.messageId, hydrated.snapshot().id)
            val source = own(authority.observe(hydrated)) { it.cancel() }
            search.release()
            assertNull(contentPhase("search observation release") { status.next() })
            assertTrue(authority.isCurrent())
            // Hydration supplies the initial image. A real embed event updates that held source
            // without admitting the detached result into chronological history or reading state.
            val title = "observed after the search was released"
            proof.setMessageEmbedTitle(FfiProofServer.PRIMARY, target.messageId, title)
            val updated =
                contentPhase("detached embed replacement after search release") {
                    var value = own(checkNotNull(source.next()))
                    while (value.snapshot().embeds?.singleOrNull()?.title != title) {
                        value = own(checkNotNull(source.next()))
                    }
                    value
                }
            assertEquals(target.messageId, updated.snapshot().id)
            assertEquals(hydrated.snapshot().content, updated.snapshot().content)
            assertNull(session.readingPosition(channel))
            source.cancel()
            assertNull(contentPhase("detached source cancellation") { source.next() })
        }
    }

    /** One current image for failure evidence; never waits for or retries another generation. */
    private suspend fun searchTargetEvidence(session: FfiSession, channel: String): String {
        val before = session.generation()
        val channelObserver = session.observeChannels()
        val channels =
            try {
                channelObserver.snapshot()
            } finally {
                channelObserver.cancel()
                channelObserver.close()
            }
        val connectionObserver = session.observeConnection()
        val connection =
            try {
                withTimeout(10000) { connectionObserver.next() }
            } finally {
                connectionObserver.cancel()
                connectionObserver.close()
            }
        return "currentBefore=$before currentAfter=${session.generation()} " +
            "channels=${channels.generation}/${channels.items.size} " +
            "containsOriginalChannel=${channels.items.any { it.id == channel }} " +
            "connection=${connection?.generation}/${connection?.state} " +
            "closed=${session.isClosed()}"
    }

    private suspend fun ProductionProofScope.openContentTimeline(
        session: FfiSession,
        channel: String,
    ): FfiTimeline {
        repeat(3) {
            contentPhase("content timeline online") { proof.waitOnline(session) }
            val generation = session.generation()
            try {
                return own(
                    session.openTimeline(
                        channel,
                        FfiTimelineOpen.Live,
                        FfiTimelineConfig(20u, 8u, FfiTimeZone.Fixed(0)),
                    )
                ) {
                    it.release()
                }
            } catch (failure: FfiTimelineException.History) {
                val reason = (failure.reason as? FfiHistoryFailure.Session)?.error
                if (
                    reason !is FfiException.Superseded ||
                        session.isClosed() ||
                        session.generation() <= generation
                )
                    throw failure
            }
        }
        throw AssertionError("content proof opening crossed three consecutive epochs")
    }

    private suspend fun ProductionProofScope.assertNewestUnavailable(timeline: FfiTimeline) =
        contentPhase("newest editable publication") {
            // The action refreshes shared evidence. If that advances the stamp, capture and apply
            // its next atomic image; an obsolete stamp is never relabeled as current by the test.
            while (true) {
                val observer = own(timeline.subscribe()) { it.cancel() }
                val image = observer.snapshot()
                own(image.stamp)
                image.items.filterIsInstance<FfiTimelineItem.Message>().forEach {
                    own(it.message)
                    own(it.content)
                }
                try {
                    assertNull(timeline.newestEditable(image.stamp))
                    retire(observer)
                    break
                } catch (_: FfiTimelineException.StaleSnapshot) {
                    retire(observer)
                    yield()
                }
            }
        }

    private suspend fun <Value> contentPhase(phase: String, work: suspend () -> Value): Value =
        try {
            withTimeout(10000) { work() }
        } catch (failure: TimeoutCancellationException) {
            throw AssertionError("content proof timed out during $phase", failure)
        }
}
