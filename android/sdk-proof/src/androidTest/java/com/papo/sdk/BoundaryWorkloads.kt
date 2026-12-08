package com.papo.sdk

import com.papo.sdk.generated.FfiCallPhase
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiTimeline
import com.papo.sdk.generated.FfiTimelineDiff
import com.papo.sdk.generated.FfiTimelineEvent
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineReadingEvent
import com.papo.sdk.generated.defaultCallSettings
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue

/** Real gateway arrivals exercise both independent production projection streams. */
internal suspend fun ProductionProofScope.measureTimelineUpdates(
    timeline: FfiTimeline,
    metrics: BoundaryMetrics,
) {
    val observer = own(timeline.subscribe()) { it.cancel() }
    val reading = own(timeline.subscribeReading()) { it.cancel() }
    val state = TimelineState()
    withContext(Dispatchers.Main) { state.apply(TimelineDelivery.Initial(observer.snapshot())) }
    val initialArrivals = reading.snapshot().arrivals.count
    try {
        repeat(32) { index ->
            val before = metrics.start()
            val id = proof.publishMessages(FfiProofServer.PRIMARY, 0u, 1u).single()
            var rows = 0
            withTimeout(10000) {
                while (state.rows.items.none { it is FfiTimelineItem.Message && it.id == id }) {
                    val event = checkNotNull(observer.next())
                    if (event is FfiTimelineEvent.Update) rows += event.diffs.sumOf(::timelineRows)
                    withContext(Dispatchers.Main) { state.apply(TimelineDelivery.Change(event)) }
                }
            }
            metrics.record("large_timeline_incremental_delivery", before, rows = rows)
            val readingStart = metrics.start()
            var deliveries = 0
            withTimeout(10000) {
                var arrivals = 0uL
                while (arrivals < initialArrivals + index.toULong() + 1uL) {
                    val event = checkNotNull(reading.next())
                    assertTrue(event is FfiTimelineReadingEvent.Update)
                    arrivals = (event as FfiTimelineReadingEvent.Update).state.arrivals.count
                    deliveries += 1
                }
            }
            metrics.record("reading_overlay_arrival_delivery", readingStart, rows = deliveries)
        }
    } finally {
        withContext(NonCancellable + Dispatchers.Main) { state.close() }
        observer.cancel()
        reading.cancel()
    }
}

/**
 * The real SDK and gateway use the fixture's media port; this is not a physical-device benchmark.
 */
internal suspend fun ProductionProofScope.measureCallControls(
    session: FfiSession,
    metrics: BoundaryMetrics,
) {
    val started = metrics.start()
    val call =
        own(session.joinCall(proof.voiceChannel(FfiProofServer.PRIMARY), defaultCallSettings())) {
            it.leave()
        }
    val observer = own(call.subscribe()) { it.cancel() }
    try {
        withTimeout(10000) {
            while (true) {
                val state = checkNotNull(observer.next())
                check(state.phase !is FfiCallPhase.Ended) { "fixture call ended before joining" }
                if (state.phase == FfiCallPhase.Joined || state.phase == FfiCallPhase.Connected)
                    break
            }
        }
        metrics.record("sdk_call_join_with_fixture_media_port", started)
        val attempt = call.attempt()
        repeat(64) { index ->
            val before = metrics.start()
            val volume = (50 + index).toUShort()
            call.setInputVolume(volume)
            withTimeout(10000) {
                var snapshot = checkNotNull(observer.next())
                while (snapshot.settings.inputVolumePercent != volume) snapshot =
                    checkNotNull(observer.next())
                assertEquals(attempt, snapshot.attempt)
                metrics.record(
                    "call_control_snapshot_fixture_media_port",
                    before,
                    rows = snapshot.participants.size,
                )
            }
        }
        call.leave()
        withTimeout(10000) {
            while (checkNotNull(observer.next()).phase !is FfiCallPhase.Ended) Unit
        }
        assertEquals(attempt, call.snapshot().attempt)
        assertTrue(runCatching { call.setMuted(false) }.isFailure)
    } finally {
        call.leave()
        observer.cancel()
    }
}

/** A bounded producer reaches the actual SDK staging writer without another Android cache. */
internal suspend fun ProductionProofScope.measureAttachmentAdmission(
    session: FfiSession,
    metrics: BoundaryMetrics,
) {
    val before = metrics.start()
    val input = own(session.beginAttachmentInput()) { it.cancel() }
    val pending = own(input.pending()) { it.release() }
    val chunk = ByteArray(65536) { (it % 251).toByte() }
    repeat(64) { input.write(chunk) }
    input.finish()
    val staged = own(withTimeout(10000) { pending.wait() }) { it.release() }
    assertEquals(4uL * 1024uL * 1024uL, staged.sizeBytes())
    metrics.record(
        "bounded_sdk_attachment_admission_4mib",
        before,
        bytes = staged.sizeBytes().toLong(),
    )
}

private fun timelineRows(diff: FfiTimelineDiff): Int =
    when (diff) {
        is FfiTimelineDiff.Append -> diff.values.size
        is FfiTimelineDiff.Reset -> diff.values.size
        is FfiTimelineDiff.Insert,
        is FfiTimelineDiff.Set,
        is FfiTimelineDiff.PushFront,
        is FfiTimelineDiff.PushBack -> 1
        else -> 0
    }
