package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiHistoryClosedReason
import com.papo.sdk.generated.FfiHistoryFailure
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiTimeZone
import com.papo.sdk.generated.FfiTimeline
import com.papo.sdk.generated.FfiTimelineConfig
import com.papo.sdk.generated.FfiTimelineDiff
import com.papo.sdk.generated.FfiTimelineEvent
import com.papo.sdk.generated.FfiTimelineException
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineOpen
import com.papo.sdk.generated.FfiTimelineSubscription
import com.papo.sdk.generated.FfiVisibilityContinuity
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class TimelineBoundaryProofTest {
    @Test(timeout = 60000)
    fun ordinarySdkDiffsRetainUntouchedRowsAndLagRecoversWithTheCanonicalReset() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            val timeline = openLiveTimeline(session, channel, 32u, "incremental owner")
            val lagTimeline = openLiveTimeline(session, channel, 1u, "lag owner")
            val fast = own(timeline.subscribe()) { it.cancel() }
            // Both lag subscriptions share one capacity-1 publisher. Driving one causes actual
            // queued publications for the other, without relying on background polling.
            val lagDriver = own(lagTimeline.subscribe()) { it.cancel() }
            val slow = own(lagTimeline.subscribe()) { it.cancel() }
            val fastState = TimelineState()
            val lagState = TimelineState()
            val slowState = TimelineState()
            withContext(Dispatchers.Main) {
                fastState.apply(TimelineDelivery.Initial(fast.snapshot()))
                lagState.apply(TimelineDelivery.Initial(lagDriver.snapshot()))
                slowState.apply(TimelineDelivery.Initial(slow.snapshot()))
            }
            var retainedIncrementalRows = 0

            repeat(4) {
                val latest = proof.publishMessages(FfiProofServer.PRIMARY, 0u, 1u).single()
                retainedIncrementalRows += applyThroughMessage(fast, fastState, latest)
                applyThroughMessage(lagDriver, lagState, latest)
            }
            assertTrue(
                "the generated boundary must exercise an actual incremental publication",
                retainedIncrementalRows > 0,
            )
            val recovered = withTimeout(10000) { checkNotNull(slow.next()) }
            assertTrue(recovered is FfiTimelineEvent.Update)
            assertTrue(
                (recovered as FfiTimelineEvent.Update).diffs.any { it is FfiTimelineDiff.Reset }
            )
            withContext(Dispatchers.Main) { slowState.apply(TimelineDelivery.Change(recovered)) }
            assertEquals(messageIds(fastState), messageIds(slowState))
            slow.cancel()
            assertNull(slow.next())
            timeline.release()
            assertNull(fast.next())
        }
    }

    @Test(timeout = 60000)
    fun publicationEvidenceFromAnotherWindowCannotAdvanceReading() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            val first = openLiveTimeline(session, channel, 8u, "first evidence owner")
            val second = openLiveTimeline(session, channel, 8u, "second evidence owner")
            val firstObserver = own(first.subscribe()) { it.cancel() }
            val wrong = firstObserver.snapshot()
            val id = wrong.items.filterIsInstance<FfiTimelineItem.Message>().first().id
            val result = runCatching {
                second.reportVisible(wrong.stamp, listOf(id), FfiVisibilityContinuity.DISCONTINUOUS)
            }
            assertTrue(result.exceptionOrNull() is FfiTimelineException.StaleSnapshot)
        }
    }

    @Test(timeout = 60000)
    fun replacementClosesOriginalTimelineInsteadOfRetargetingNewSession() = runBlocking {
        withProductionProof {
            val original = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(original)
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            val timeline = openLiveTimeline(original, channel, 4u, "original account")
            val observer = own(timeline.subscribe()) { it.cancel() }
            val lateOriginalImage = TimelineDelivery.Initial(observer.snapshot())
            val retiredState = TimelineState()
            withContext(Dispatchers.Main) {
                retiredState.apply(lateOriginalImage)
                assertTrue(retiredState.rows.items.isNotEmpty())
                retiredState.close()
                retiredState.close()
            }
            val replacement = own(proof.replaceAccount(FfiProofServer.PRIMARY))
            proof.waitOnline(replacement)
            assertTrue(original.isClosed())
            assertTrue(!replacement.isClosed())
            val closure =
                withTimeout(10000) {
                    var event: FfiTimelineEvent? = observer.next()
                    while (event is FfiTimelineEvent.Update) event = observer.next()
                    event
                }
            assertTrue(closure is FfiTimelineEvent.Closed)
            assertEquals(
                FfiHistoryClosedReason.ACCOUNT_CLOSED,
                (closure as FfiTimelineEvent.Closed).reason,
            )
            val fresh = openLiveTimeline(replacement, channel, 4u, "replacement account")
            val freshImage = own(fresh.subscribe()) { it.cancel() }.snapshot()
            val replacementState = TimelineState()
            withContext(Dispatchers.Main) {
                replacementState.apply(TimelineDelivery.Initial(freshImage))
                retiredState.apply(lateOriginalImage)
                retiredState.apply(TimelineDelivery.Change(closure))
                assertTrue(retiredState.isClosed)
                assertTrue(retiredState.rows.items.isEmpty())
                assertNull(retiredState.stamp)
                assertTrue(replacementState.rows.items.isNotEmpty())
                replacementState.close()
            }
        }
    }

    /** A read admitted across a real epoch change can be retried on the same live session. */
    private suspend fun ProductionProofScope.openLiveTimeline(
        session: FfiSession,
        channel: String,
        capacity: UInt,
        phase: String,
    ): FfiTimeline {
        var last: FfiTimelineException.History? = null
        repeat(3) {
            val admittedGeneration = awaitInitialHistoryCatchup(session, phase)
            try {
                return own(session.openTimeline(channel, FfiTimelineOpen.Live, config(capacity))) {
                    it.release()
                }
            } catch (failure: FfiTimelineException.History) {
                val error = (failure.reason as? FfiHistoryFailure.Session)?.error
                if (error !is FfiException.Superseded) {
                    throw AssertionError(
                        "$phase: timeline open refused after fixture history catch-up " +
                            "(generation=$admittedGeneration, current=${session.generation()})",
                        failure,
                    )
                }
                // Do not turn revocation, an unchanged epoch, or another history failure into
                // success. The old observer's exact AccountClosed assertion stays separate.
                if (session.isClosed() || session.generation() <= admittedGeneration) {
                    throw AssertionError("$phase: superseded without a newer live epoch", failure)
                }
                last = failure
            }
        }
        throw AssertionError("$phase: timeline opening crossed three consecutive epochs", last)
    }

    /** Applies real ordered batches and checks identity only for rows the batch did not replace. */
    private suspend fun applyThroughMessage(
        observer: FfiTimelineSubscription,
        state: TimelineState,
        id: String,
    ): Int =
        withTimeout(10000) {
            var retained = 0
            while (messageIds(state).none { it == id }) {
                val event = checkNotNull(observer.next())
                assertTrue(
                    "timeline closed before the authored message arrived",
                    event is FfiTimelineEvent.Update,
                )
                val update = event as FfiTimelineEvent.Update
                withContext(Dispatchers.Main) {
                    val previous = state.rows.items.filterIsInstance<FfiTimelineItem.Message>()
                    state.apply(TimelineDelivery.Change(update))
                    if (
                        update.diffs.isNotEmpty() &&
                            update.diffs.none { it is FfiTimelineDiff.Reset }
                    ) {
                        val replacements =
                            update.diffs.flatMap { it.suppliedMessages() }.map { it.id }.toSet()
                        val current =
                            state.rows.items
                                .filterIsInstance<FfiTimelineItem.Message>()
                                .associateBy { it.id }
                        for (row in previous) {
                            val remaining = current[row.id]
                            if (remaining != null && row.id !in replacements) {
                                assertSame(
                                    "an untouched row was reconstructed by Kotlin",
                                    row,
                                    remaining,
                                )
                                retained++
                            }
                        }
                    }
                }
            }
            retained
        }

    private fun FfiTimelineDiff.suppliedMessages(): List<FfiTimelineItem.Message> =
        when (this) {
            is FfiTimelineDiff.Append -> values
            is FfiTimelineDiff.PushFront -> listOf(value)
            is FfiTimelineDiff.PushBack -> listOf(value)
            is FfiTimelineDiff.Insert -> listOf(value)
            is FfiTimelineDiff.Set -> listOf(value)
            is FfiTimelineDiff.Reset -> values
            else -> emptyList()
        }.filterIsInstance<FfiTimelineItem.Message>()

    private fun config(capacity: UInt) =
        FfiTimelineConfig(
            pageSize = 100u.toUByte(),
            subscriberCapacity = capacity,
            timeZone = FfiTimeZone.Fixed(0),
        )

    private fun messageIds(state: TimelineState) =
        state.rows.items.filterIsInstance<FfiTimelineItem.Message>().map { it.id }
}
