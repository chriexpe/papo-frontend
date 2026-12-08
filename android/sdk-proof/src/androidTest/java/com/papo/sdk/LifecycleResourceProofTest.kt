package com.papo.sdk

import android.os.SystemClock
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiMemberDiff
import com.papo.sdk.generated.FfiMemberItem
import com.papo.sdk.generated.FfiProofConfig
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Ownership assertions accompany resource samples; allocator reuse is measured, not assumed. */
@RunWith(AndroidJUnit4::class)
class LifecycleResourceProofTest {
    @Test(timeout = 180000)
    fun retiredObserversAndBlockedListenerShutdownProduceMeasuredLifecycleEvidence() = runBlocking {
        val metrics = LifecycleResourceMetrics()
        try {
            metrics.sample("baseline")
            withProductionProof(
                FfiProofConfig(messagesPerChannel = 64u, members = 128u, channels = 32u)
            ) {
                val session = own(proof.login(FfiProofServer.PRIMARY))
                withTimeout(10000) { proof.waitOnline(session) }
                withTimeout(10000) { awaitRoster(session, 129) }
                metrics.phase = "lifecycle_start_stop_restart"
                measureLifecycleRestart(session, metrics)
                repeat(LifecycleResourceMetrics.WARMUP_BATCHES) { batch ->
                    metrics.phase = "warmup_observer_batch"
                    val started = SystemClock.elapsedRealtimeNanos()
                    withTimeout(15000) { observerBatch(session, metrics) }
                    yield()
                    metrics.sample(
                        "post_warmup",
                        batch,
                        SystemClock.elapsedRealtimeNanos() - started,
                    )
                }
                repeat(LifecycleResourceMetrics.MEASURED_BATCHES) { batch ->
                    metrics.phase = "measured_observer_batch"
                    val started = SystemClock.elapsedRealtimeNanos()
                    withTimeout(15000) { observerBatch(session, metrics) }
                    yield()
                    metrics.sample(
                        "post_close",
                        batch,
                        SystemClock.elapsedRealtimeNanos() - started,
                    )
                }
                assertEquals(1024, metrics.retiredObservers)
                measureBlockedListenerShutdown(session, metrics)
            }
            metrics.sample("fixture_closed")
            metrics.complete = true
        } finally {
            metrics.write()
        }
    }

    private suspend fun awaitRoster(session: FfiSession, count: Int) {
        val observer = session.observeMembers()
        try {
            val members = SdkList<FfiMemberItem>()
            withContext(Dispatchers.Main) { members.reset(observer.snapshot().items) }
            while (members.items.size < count) {
                val update = checkNotNull(observer.next())
                withContext(Dispatchers.Main) {
                    members.apply(update.diffs, FfiMemberDiff::asListEdit)
                }
            }
            assertEquals(count, members.items.size)
        } finally {
            observer.cancel()
            observer.close()
        }
    }

    private suspend fun observerBatch(session: FfiSession, metrics: LifecycleResourceMetrics) {
        repeat(LifecycleResourceMetrics.CYCLES_PER_BATCH) {
            retire(
                session.observeChannels(),
                initial = { assertEquals(33, it.snapshot().items.size) },
                cancel = { it.cancel() },
                next = { it.next() },
            )
            metrics.retiredObservers += 1
            retire(
                session.observeMembers(),
                initial = { assertEquals(129, it.snapshot().items.size) },
                cancel = { it.cancel() },
                next = { it.next() },
            )
            metrics.retiredObservers += 1
            retire(
                session.observeConnection(),
                initial = { assertTrue(it.next() != null) },
                cancel = { it.cancel() },
                next = { it.next() },
            )
            metrics.retiredObservers += 1
            retire(
                session.subscribeCalls(),
                initial = {
                    val view = checkNotNull(it.next())
                    try {
                        assertTrue(view.generation > 0uL)
                    } finally {
                        view.active?.close()
                        view.rooms.forEach { room -> room.close() }
                    }
                },
                cancel = { it.cancel() },
                next = { it.next() },
            )
            metrics.retiredObservers += 1
        }
    }

    private suspend fun <Observer : AutoCloseable> retire(
        observer: Observer,
        initial: suspend (Observer) -> Unit,
        cancel: (Observer) -> Unit,
        next: suspend (Observer) -> Any?,
    ) {
        try {
            initial(observer)
            cancel(observer)
            assertNull(next(observer))
        } finally {
            try {
                cancel(observer)
            } finally {
                observer.close()
            }
        }
    }
}
