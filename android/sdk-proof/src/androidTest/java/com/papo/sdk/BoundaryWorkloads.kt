package com.papo.sdk

import com.papo.sdk.generated.FfiCallPhase
import com.papo.sdk.generated.FfiMemberDiff
import com.papo.sdk.generated.FfiMemberItem
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiTimeline
import com.papo.sdk.generated.FfiTimelineDiff
import com.papo.sdk.generated.FfiTimelineEvent
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineReadingEvent
import com.papo.sdk.generated.FfiVoiceCapability
import com.papo.sdk.generated.defaultCallSettings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue

/** Observe the original session on the test dispatcher; no new transport or retry owner. */
internal fun CoroutineScope.captureConnectionObservations(
    session: FfiSession,
    metrics: BoundaryMetrics,
    slot: Int,
): Job =
    launch(start = CoroutineStart.UNDISPATCHED) {
        val observer = session.observeConnection()
        try {
            while (true) {
                val status = observer.next() ?: break
                metrics.connection(slot, status)
            }
        } finally {
            observer.cancel()
            observer.close()
        }
    }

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
            val before = metrics.start("large_timeline_incremental_delivery", index)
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
            val readingStart = metrics.start("reading_overlay_arrival_delivery", index)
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

/** Each join completes only when its exact member reaches the observed production list. */
internal suspend fun ProductionProofScope.measureMemberUpdates(
    session: FfiSession,
    metrics: BoundaryMetrics,
) {
    val ready = metrics.start("large_member_roster_ready")
    val observer = own(session.observeMembers()) { it.cancel() }
    val initial = observer.snapshot()
    val members = SdkList<FfiMemberItem>()
    var generation = initial.generation
    var version = initial.version
    withContext(Dispatchers.Main) { members.reset(initial.items) }
    withTimeout(15000) {
        // The fixture has 512 seeded members plus the authenticated account's own row.
        while (members.items.size < 513) {
            val update = checkNotNull(observer.next())
            generation = update.generation
            version = update.version
            withContext(Dispatchers.Main) {
                members.apply(update.diffs, FfiMemberDiff::asListEdit)
            }
        }
    }
    metrics.record("large_member_roster_ready", ready, rows = members.items.size)
    repeat(16) { index ->
        val before = metrics.start("large_member_snapshot_marshalling", index)
        val observation = session.observeMembers()
        try {
            metrics.record(
                "large_member_snapshot_marshalling",
                before,
                rows = observation.snapshot().items.size,
            )
        } finally {
            observation.cancel()
            observation.close()
        }
    }
    repeat(8) { index ->
        val before = metrics.start("member_incremental_delivery", index)
        metrics.progress("member_rows_before", members.items.size.toLong())
        metrics.progress("projection_generation", generation.toLong())
        metrics.progress("projection_version", version.toLong())
        val target = proof.addMember(FfiProofServer.PRIMARY, (9000 + index).toUInt())
        var rows = 0
        var deliveries = 0
        try {
            withTimeout(10000) {
                while (members.items.none { it.id == target }) {
                    val update = checkNotNull(observer.next())
                    generation = update.generation
                    version = update.version
                    rows += update.diffs.sumOf(::memberRows)
                    deliveries += 1
                    withContext(Dispatchers.Main) {
                        members.apply(update.diffs, FfiMemberDiff::asListEdit)
                    }
                    metrics.progress("projection_generation", generation.toLong())
                    metrics.progress("projection_version", version.toLong())
                    metrics.progress("member_rows_applied", members.items.size.toLong())
                    metrics.progress("deliveries", deliveries.toLong())
                }
            }
        } catch (failure: TimeoutCancellationException) {
            val current = session.observeMembers()
            try {
                val snapshot = current.snapshot()
                metrics.progress("current_sdk_member_rows", snapshot.items.size.toLong())
                metrics.progress(
                    "target_in_current_sdk_snapshot",
                    snapshot.items.any { it.id == target },
                )
                metrics.progress("current_sdk_generation", snapshot.generation.toLong())
                metrics.progress("current_sdk_version", snapshot.version.toLong())
                metrics.progress("current_session_generation", session.generation().toLong())
                val diagnostics = session.admissionDiagnostics()
                metrics.progress("dropped_resource_rows", diagnostics.droppedRows.toLong())
                metrics.progress(
                    "rejected_resource_replacements",
                    diagnostics.rejectedReplacements.toLong(),
                )
            } finally {
                current.cancel()
                current.close()
            }
            // This separate bounded diagnostic never extends the operation's ten-second deadline.
            runCatching { withTimeout(1000) { proof.requestCounts(FfiProofServer.PRIMARY) } }
                .getOrNull()
                ?.let { counts ->
                    metrics.progress("member_list_requests", counts.memberListRequests.toLong())
                    metrics.progress(
                        "member_summary_requests",
                        counts.memberSummaryRequests.toLong(),
                    )
                }
            throw failure
        }
        metrics.record("member_incremental_delivery", before, rows = rows)
    }
    observer.cancel()
}

/**
 * The real SDK and gateway use the fixture's media port; this is not a physical-device benchmark.
 */
internal suspend fun ProductionProofScope.measureCallControls(
    session: FfiSession,
    metrics: BoundaryMetrics,
) {
    val channel = proof.voiceChannel(FfiProofServer.PRIMARY)
    val readiness = metrics.start("sdk_call_readiness_fixture_media_port")
    // Login's earlier Online image does not admit a call after unrelated workloads/reconnects.
    // Await the same session's shared readiness; a persistent outage still fails this deadline.
    val generation = withTimeout(10000) { session.awaitVoiceReadiness(channel, metrics) }
    metrics.record("sdk_call_readiness_fixture_media_port", readiness)
    val started = metrics.start("sdk_call_join_with_fixture_media_port")
    metrics.progress("ready_generation", generation.toLong())
    metrics.progress("current_session_generation", session.generation().toLong())
    val call =
        own(session.joinCall(channel, defaultCallSettings())) { it.leave() }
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
            val before = metrics.start("call_control_snapshot_fixture_media_port", index)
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
        val ending = metrics.start("sdk_call_leave_with_fixture_media_port")
        call.leave()
        withTimeout(10000) {
            while (checkNotNull(observer.next()).phase !is FfiCallPhase.Ended) Unit
        }
        assertEquals(attempt, call.snapshot().attempt)
        assertTrue(runCatching { call.setMuted(false) }.isFailure)
        metrics.record("sdk_call_leave_with_fixture_media_port", ending)
    } finally {
        call.leave()
        observer.cancel()
    }
}

/** Consume shared permission/generation facts, then attempt admission once without a join retry. */
private suspend fun FfiSession.awaitVoiceReadiness(
    channel: String,
    metrics: BoundaryMetrics,
): ULong {
    val observer = subscribeCalls()
    try {
        var images = 0L
        while (true) {
            val view = checkNotNull(observer.next()) { "fixture call view closed before readiness" }
            try {
                images += 1
                metrics.progress("call_view_deliveries", images)
                metrics.progress("call_view_generation", view.generation.toLong())
                val current = generation()
                metrics.progress("current_session_generation", current.toLong())
                if (view.generation != current) continue
                when (view.voiceAccess.firstOrNull { it.channelId == channel }?.capability) {
                    FfiVoiceCapability.ALLOWED -> return view.generation
                    FfiVoiceCapability.DENIED,
                    FfiVoiceCapability.NOT_VOICE_CHANNEL ->
                        error("fixture voice channel is not joinable in the shared call view")
                    FfiVoiceCapability.UNKNOWN,
                    null -> Unit
                }
            } finally {
                view.active?.close()
                view.rooms.forEach { it.close() }
            }
        }
    } finally {
        observer.cancel()
        observer.close()
    }
}

/** A bounded producer reaches the actual SDK staging writer without another Android cache. */
internal suspend fun ProductionProofScope.measureAttachmentAdmission(
    session: FfiSession,
    metrics: BoundaryMetrics,
) {
    val before = metrics.start("bounded_sdk_attachment_admission_4mib")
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

private fun memberRows(diff: FfiMemberDiff): Int =
    when (diff) {
        is FfiMemberDiff.Append -> diff.values.size
        is FfiMemberDiff.Reset -> diff.values.size
        is FfiMemberDiff.Insert,
        is FfiMemberDiff.Set,
        is FfiMemberDiff.PushFront,
        is FfiMemberDiff.PushBack -> 1
        else -> 0
    }
