package com.papo.sdk

import android.os.Looper
import android.os.SystemClock
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiHistoryClosedReason
import com.papo.sdk.generated.FfiHistoryFailure
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiTimeZone
import com.papo.sdk.generated.FfiTimelineConfig
import com.papo.sdk.generated.FfiTimelineException
import com.papo.sdk.generated.FfiTimelineOpen
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.flow.onCompletion
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.selects.select
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue

/** Exercise the production lifecycle adapter, including its serial cancellation/join boundary. */
internal suspend fun measureLifecycleRestart(
    session: FfiSession,
    metrics: LifecycleResourceMetrics,
) {
    val firstImage = CompletableDeferred<ChannelDelivery.Initial>()
    val secondImage = CompletableDeferred<Unit>()
    val completionEntered = CompletableDeferred<Unit>()
    val allowCompletion = CompletableDeferred<Unit>()
    val state = ChannelState()
    var starts = 0
    var completions = 0
    var active = 0
    var baselines = 0
    val owner =
        withContext(Dispatchers.Main) {
            ProofLifecycleOwner().also { it.lifecycle.currentState = Lifecycle.State.CREATED }
        }
    var collectorFailure: Exception? = null
    val collection =
        session
            .channelDeliveries()
            .onStart {
                assertSame(Looper.getMainLooper(), Looper.myLooper())
                assertEquals("a new collector overlapped its predecessor", 0, active)
                starts += 1
                active += 1
            }
            .onCompletion {
                try {
                    if (starts == 1) {
                        completionEntered.complete(Unit)
                        // The real upstream observer has retired. Deliberately hold application
                        // cleanup so repeatOnLifecycle must join it before another baseline.
                        withContext(NonCancellable) { allowCompletion.await() }
                    }
                } finally {
                    active -= 1
                    completions += 1
                }
            }
            .collectWhileActive(owner, onFailure = { collectorFailure = it }) { delivery ->
                assertSame(Looper.getMainLooper(), Looper.myLooper())
                state.apply(delivery)
                if (delivery is ChannelDelivery.Initial) {
                    baselines += 1
                    when (baselines) {
                        1 -> firstImage.complete(delivery)
                        2 -> secondImage.complete(Unit)
                        else -> error("unexpected additional lifecycle baseline")
                    }
                }
            }
    try {
        withContext(Dispatchers.Main) { owner.lifecycle.currentState = Lifecycle.State.STARTED }
        val oldImage = withTimeout(10000) { firstImage.await() }
        withContext(Dispatchers.Main) { owner.lifecycle.currentState = Lifecycle.State.CREATED }
        withTimeout(10000) { completionEntered.await() }
        withContext(Dispatchers.Main) {
            owner.lifecycle.currentState = Lifecycle.State.STARTED
            assertEquals(1, starts)
            assertEquals(1, active)
            assertEquals(1, baselines)
            assertFalse(secondImage.isCompleted)
        }
        allowCompletion.complete(Unit)
        withTimeout(10000) { secondImage.await() }
        withContext(Dispatchers.Main) {
            assertEquals(2, starts)
            assertEquals(1, completions)
            assertEquals(1, active)
            owner.lifecycle.currentState = Lifecycle.State.DESTROYED
        }
        withTimeout(10000) { collection.join() }
        withContext(Dispatchers.Main) {
            assertEquals(null, collectorFailure)
            assertEquals(2, completions)
            assertEquals(0, active)
            state.close()
            state.apply(oldImage)
            assertTrue(state.isClosed)
            assertTrue(state.rows.items.isEmpty())
        }
        metrics.lifecycleAdapter =
            JSONObject()
                .put("collector_starts", starts)
                .put("collector_completions", completions)
                .put("baselines", baselines)
                .put("serialized_restart", true)
                .put("late_state_ignored", true)
    } finally {
        allowCompletion.complete(Unit)
        withContext(NonCancellable) {
            withContext(Dispatchers.Main) {
                owner.lifecycle.currentState = Lifecycle.State.DESTROYED
                state.close()
            }
            withTimeout(10000) { collection.cancelAndJoin() }
        }
    }
}

/** The caller's blocked application code and the fixture's held response are released afterward. */
internal suspend fun ProductionProofScope.measureBlockedListenerShutdown(
    session: FfiSession,
    metrics: LifecycleResourceMetrics,
) = coroutineScope {
    metrics.phase = "installing_uncached_history_barrier"
    val entered = CompletableDeferred<Unit>()
    val unblock = CountDownLatch(1)
    val callbacks = AtomicInteger()
    // Only the first two fixture channels have messages. Login can already fetch their unread
    // heads, so Live on either may use proven cache without making the request this case holds.
    // This empty channel has no head and has never been opened by the observer-only workloads.
    val channelIndex = 2u
    val channel = proof.channelIds(FfiProofServer.PRIMARY)[channelIndex.toInt()]
    val hold = own(proof.holdHistory(FfiProofServer.PRIMARY, channelIndex)) { it.release() }
    val blocked =
        async(Dispatchers.Default) {
            session.channelDeliveries().collect {
                callbacks.incrementAndGet()
                entered.complete(Unit)
                unblock.await() // Application listener code does not cooperate with cancellation.
            }
        }
    val request = async {
        runCatching {
            own(
                session.openTimeline(
                    channel,
                    FfiTimelineOpen.Live,
                    FfiTimelineConfig(32u.toUByte(), 4u, FfiTimeZone.Fixed(0)),
                )
            ) {
                it.release()
            }
        }
    }
    val admitted = async { hold.waitStarted() }
    try {
        metrics.phase = "awaiting_blocked_listener"
        withTimeout(10000) {
            select {
                entered.onAwait {}
                request.onAwait {
                    it.getOrThrow()
                    error("uncached history completed before its fixture barrier")
                }
                blocked.onAwait { error("application listener completed before admission") }
            }
            metrics.phase = "awaiting_uncached_history_admission"
            select {
                admitted.onAwait {}
                request.onAwait {
                    it.getOrThrow()
                    error("uncached history completed before its fixture barrier")
                }
                blocked.onAwait { error("application listener completed before admission") }
            }
        }
        assertFalse(request.isCompleted)
        assertFalse(blocked.isCompleted)
        metrics.phase = "shutdown_with_listener_blocked_and_request_held"
        val started = SystemClock.elapsedRealtimeNanos()
        val report = withTimeout(10000) { withContext(Dispatchers.IO) { client.shutdown() } }
        val elapsed = SystemClock.elapsedRealtimeNanos() - started
        // Keep the actual report before any assertion can fail. Writer reports retain historical
        // unacknowledged work too; counts alone cannot identify a shutdown-time persistence fault.
        val shutdown =
            JSONObject()
                .put("elapsed_ns", elapsed)
                .put("listener_blocked_at_completion", !blocked.isCompleted && unblock.count == 1L)
                .put("listener_callbacks_before_release", callbacks.get())
                .put("held_request_admitted", true)
                .put("held_request_rejected", JSONObject.NULL)
                .put("client_closed", client.isClosed())
                .put("session_closed", session.isClosed())
                .put("reads_drained", report.readsDrained)
                .put("state_writer_finished", report.state.finished)
                .put("shared_writer_finished", report.shared.finished)
                .put("state", report.state.diagnosticSnapshot())
                .put("shared", report.shared.diagnosticSnapshot())
        metrics.shutdown = shutdown
        assertTrue(client.isClosed())
        assertTrue(session.isClosed())
        assertFalse(blocked.isCompleted)
        assertEquals(1L, unblock.count)
        assertEquals(1, callbacks.get())
        val rejected = withTimeout(10000) { request.await() }.exceptionOrNull()
        shutdown.put("held_request_rejected", isAccountClosure(rejected))
        assertTrue(
            "held history did not terminate with account closure",
            isAccountClosure(rejected),
        )
        assertTrue(report.readsDrained)
        assertTrue(report.state.finished)
        assertTrue(report.shared.finished)
        assertFalse(report.state.deadlineReached)
        assertFalse(report.shared.deadlineReached)
        assertTrue(
            "state writer has unacknowledged work: $shutdown",
            report.state.unpersisted.isEmpty(),
        )
        assertTrue(
            "shared writer has unacknowledged work: $shutdown",
            report.shared.unpersisted.isEmpty(),
        )
        assertTrue("state writer recorded failures: $shutdown", report.state.failures.isEmpty())
        assertTrue("shared writer recorded failures: $shutdown", report.shared.failures.isEmpty())
        metrics.sample("shutdown_listener_blocked")
        blocked.cancel()
        assertFalse(blocked.isCompleted)
    } finally {
        unblock.countDown()
        hold.release()
        withContext(NonCancellable) {
            withTimeout(10000) {
                blocked.cancelAndJoin()
                request.cancelAndJoin()
                admitted.cancelAndJoin()
            }
        }
    }
    assertEquals(1, callbacks.get())
    metrics.sample("listener_retired")
}

private class ProofLifecycleOwner : LifecycleOwner {
    override val lifecycle = LifecycleRegistry(this)
}

private fun isAccountClosure(failure: Throwable?): Boolean =
    when (failure) {
        is FfiTimelineException.Closed -> failure.reason == FfiHistoryClosedReason.ACCOUNT_CLOSED
        is FfiTimelineException.History ->
            when (val reason = failure.reason) {
                is FfiHistoryFailure.Closed ->
                    reason.reason == FfiHistoryClosedReason.ACCOUNT_CLOSED
                is FfiHistoryFailure.Session -> reason.error is FfiException.Closed
                else -> false
            }
        else -> false
    }
