package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiHistoryClosedReason
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiTimeZone
import com.papo.sdk.generated.FfiTimelineConfig
import com.papo.sdk.generated.FfiTimelineDiff
import com.papo.sdk.generated.FfiTimelineEvent
import com.papo.sdk.generated.FfiTimelineException
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineOpen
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
    fun actualSdkDiffsRetainNativeRowsAndLagRecoversWithTheCanonicalReset() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            val timeline =
                own(session.openTimeline(channel, FfiTimelineOpen.Live, config(1u))) {
                    it.release()
                }
            val fast = own(timeline.subscribe()) { it.cancel() }
            val slow = own(timeline.subscribe()) { it.cancel() }
            val fastState = TimelineState()
            val slowState = TimelineState()
            withContext(Dispatchers.Main) {
                fastState.apply(TimelineDelivery.Initial(fast.snapshot()))
                slowState.apply(TimelineDelivery.Initial(slow.snapshot()))
            }
            val anchor = fastState.rows.items.filterIsInstance<FfiTimelineItem.Message>().first()

            repeat(4) {
                val latest = proof.publishMessages(FfiProofServer.PRIMARY, 0u, 1u).single()
                withTimeout(10000) {
                    while (
                        fastState.rows.items.none {
                            it is FfiTimelineItem.Message && it.id == latest
                        }
                    ) {
                        val next = checkNotNull(fast.next())
                        withContext(Dispatchers.Main) {
                            fastState.apply(TimelineDelivery.Change(next))
                        }
                    }
                }
            }
            assertSame(
                anchor,
                fastState.rows.items.filterIsInstance<FfiTimelineItem.Message>().first {
                    it.id == anchor.id
                },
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
            val first =
                own(session.openTimeline(channel, FfiTimelineOpen.Live, config(8u))) {
                    it.release()
                }
            val second =
                own(session.openTimeline(channel, FfiTimelineOpen.Live, config(8u))) {
                    it.release()
                }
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
            val timeline =
                own(original.openTimeline(channel, FfiTimelineOpen.Live, config(4u))) {
                    it.release()
                }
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
            val fresh =
                own(replacement.openTimeline(channel, FfiTimelineOpen.Live, config(4u))) {
                    it.release()
                }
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

    private fun config(capacity: UInt) =
        FfiTimelineConfig(
            pageSize = 100u.toUByte(),
            subscriberCapacity = capacity,
            timeZone = FfiTimeZone.Fixed(0),
        )

    private fun messageIds(state: TimelineState) =
        state.rows.items.filterIsInstance<FfiTimelineItem.Message>().map { it.id }
}
