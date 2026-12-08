package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiChannelDiff
import com.papo.sdk.generated.FfiMemberDiff
import com.papo.sdk.generated.FfiMemberItem
import com.papo.sdk.generated.FfiProofConfig
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiReplyOriginal
import com.papo.sdk.generated.FfiTimeZone
import com.papo.sdk.generated.FfiTimelineConfig
import com.papo.sdk.generated.FfiTimelineDirection
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineOpen
import com.papo.sdk.generated.FfiTimelineSnapshot
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Captures actual costs; timing/memory numbers are artifacts, never invented pass thresholds. */
@RunWith(AndroidJUnit4::class)
class BoundaryPerformanceTest {
    @Test(timeout = 180000)
    fun representativeGeneratedBoundaryWorkloadsWriteNumericMeasurements() = runBlocking {
        val metrics = BoundaryMetrics()
        try {
            withProductionProof(
                FfiProofConfig(messagesPerChannel = 1200u, members = 512u, channels = 128u)
            ) {
                val started = metrics.start()
                val primary = own(proof.login(FfiProofServer.PRIMARY))
                val secondary = own(proof.login(FfiProofServer.SECONDARY))
                proof.waitOnline(primary)
                proof.waitOnline(secondary)
                metrics.record("two_independent_account_login_and_online", started)
                val channels = proof.channelIds(FfiProofServer.PRIMARY)
                val config = FfiTimelineConfig(100u.toUByte(), 8u, FfiTimeZone.Fixed(0))
                val openStart = metrics.start()
                val timeline =
                    own(primary.openTimeline(channels.first(), FfiTimelineOpen.Live, config)) {
                        it.release()
                    }
                repeat(9) { timeline.paginate(FfiTimelineDirection.OLDER) }
                metrics.record("load_1000_row_history_window", openStart)

                repeat(12) {
                    val before = metrics.start()
                    val observer = timeline.subscribe()
                    try {
                        val snapshot = observer.snapshot()
                        val count = snapshot.items.count { it is FfiTimelineItem.Message }
                        assertTrue(count >= 900)
                        metrics.record("large_timeline_snapshot_marshalling", before, rows = count)
                        val applyStart = metrics.start()
                        withContext(Dispatchers.Main) {
                            val state = TimelineState()
                            state.apply(TimelineDelivery.Initial(snapshot))
                            assertEquals(snapshot.items.size, state.rows.items.size)
                            state.close()
                        }
                        metrics.record(
                            "large_timeline_main_thread_application",
                            applyStart,
                            rows = count,
                        )
                        closeSnapshot(snapshot)
                    } finally {
                        observer.cancel()
                        observer.close()
                    }
                }
                measureTimelineUpdates(timeline, metrics)

                val memberObserver = own(primary.observeMembers()) { it.cancel() }
                val members = SdkList<FfiMemberItem>()
                withContext(Dispatchers.Main) { members.reset(memberObserver.snapshot().items) }
                withTimeout(15000) {
                    while (members.items.size < 512) {
                        val update = checkNotNull(memberObserver.next())
                        withContext(Dispatchers.Main) {
                            members.apply(update.diffs, FfiMemberDiff::asListEdit)
                        }
                    }
                }
                repeat(16) {
                    val before = metrics.start()
                    val observation = primary.observeMembers()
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
                    val before = metrics.start()
                    val previous = members.items.size
                    proof.addMember(FfiProofServer.PRIMARY, (9000 + index).toUInt())
                    var rows = 0
                    withTimeout(10000) {
                        while (members.items.size == previous) {
                            val update = checkNotNull(memberObserver.next())
                            rows += update.diffs.sumOf(::memberRows)
                            withContext(Dispatchers.Main) {
                                members.apply(update.diffs, FfiMemberDiff::asListEdit)
                            }
                        }
                    }
                    metrics.record("member_incremental_delivery", before, rows = rows)
                }

                val channelObserver = own(primary.observeChannels()) { it.cancel() }
                val state = ChannelState()
                withContext(Dispatchers.Main) {
                    state.apply(ChannelDelivery.Initial(channelObserver.snapshot()))
                }
                repeat(16) { index ->
                    val before = metrics.start()
                    val expected = "boundary-measured-$index"
                    proof.renameChannel(FfiProofServer.PRIMARY, 0u, expected)
                    var rows = 0
                    withTimeout(10000) {
                        while (state.rows.items.none { it.name == expected }) {
                            val update = checkNotNull(channelObserver.next())
                            rows += update.diffs.sumOf(::channelRows)
                            withContext(Dispatchers.Main) {
                                state.apply(ChannelDelivery.Change(update))
                            }
                        }
                    }
                    metrics.record("channel_incremental_delivery", before, rows = rows)
                }
                repeat(64) { index ->
                    val before = metrics.start()
                    val session = if (index % 2 == 0) primary else secondary
                    val observer = session.observeChannels()
                    try {
                        metrics.record(
                            "account_switch_observe_and_snapshot",
                            before,
                            rows = observer.snapshot().items.size,
                        )
                    } finally {
                        observer.cancel()
                        observer.close()
                    }
                }
                withContext(Dispatchers.Main) { state.close() }
                measureCallControls(primary, metrics)
                measureAttachmentAdmission(primary, metrics)

                val source = proof.mediaSource(FfiProofServer.PRIMARY, 4u * 1024u * 1024u)
                val media = own(primary.mediaStream(source)) { it.release() }
                val mediaStart = metrics.start()
                var offset = 0uL
                while (offset < 4uL * 1024uL * 1024uL) {
                    val bytes = media.read(offset, 65536u)
                    assertTrue(bytes.isNotEmpty() && bytes.size <= 65536)
                    offset += bytes.size.toULong()
                }
                metrics.record("bounded_encoded_media_4mib", mediaStart, bytes = offset.toLong())
                metrics.foreignCredentialCallbacks =
                    secrets.reads.get() + secrets.writes.get() + secrets.deletes.get()
                metrics.foreignCredentialThreads = secrets.callbackThreads.size
            }
            metrics.complete = true
        } finally {
            metrics.write()
        }
    }

    private fun closeSnapshot(snapshot: FfiTimelineSnapshot) {
        snapshot.stamp.close()
        for (row in snapshot.items) {
            if (row is FfiTimelineItem.Message) {
                row.message.close()
                row.content.close()
                val reply = row.reply
                if (reply is FfiReplyOriginal.Held) {
                    reply.message.close()
                    reply.content.close()
                }
            }
        }
    }

    private fun channelRows(diff: FfiChannelDiff): Int =
        when (diff) {
            is FfiChannelDiff.Append -> diff.values.size
            is FfiChannelDiff.Reset -> diff.values.size
            is FfiChannelDiff.Insert,
            is FfiChannelDiff.Set,
            is FfiChannelDiff.PushFront,
            is FfiChannelDiff.PushBack -> 1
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
}
