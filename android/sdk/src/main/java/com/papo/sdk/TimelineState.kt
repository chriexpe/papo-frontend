package com.papo.sdk

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import com.papo.sdk.generated.FfiHistoryClosedReason
import com.papo.sdk.generated.FfiTimeline
import com.papo.sdk.generated.FfiTimelineDiff
import com.papo.sdk.generated.FfiTimelineEvent
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineReadingEvent
import com.papo.sdk.generated.FfiTimelineReadingState
import com.papo.sdk.generated.FfiTimelineSnapshot
import com.papo.sdk.generated.FfiTimelineStamp
import kotlinx.coroutines.flow.Flow

/** The initial image and every following event belong to the same atomic subscription. */
sealed interface TimelineDelivery {
    data class Initial(val snapshot: FfiTimelineSnapshot) : TimelineDelivery

    data class Change(val event: FfiTimelineEvent) : TimelineDelivery
}

fun FfiTimeline.deliveries(): Flow<TimelineDelivery> =
    sdkObservation(
        open = { subscribe() },
        initial = { TimelineDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(TimelineDelivery::Change) },
        cancel = { it.cancel() },
    )

/**
 * Main-thread Compose projection. Applying a list batch and adopting its opaque reading stamp are
 * atomic. It never reports visibility, advances reading, resolves gaps, or sorts messages itself.
 *
 * Immutable leaf handles remain valid for native snapshots still being displayed. Active window and
 * subscription resources are explicitly released by their owners; replacing a leaf must not destroy
 * a stamp already captured for an in-flight visible-row report. Create a fresh State per exact
 * window. Closing this native projection clears its image and ignores late deliveries; release the
 * original SDK window separately.
 */
class TimelineState : AutoCloseable {
    val rows = SdkList<FfiTimelineItem>()
    var stamp: FfiTimelineStamp? by mutableStateOf(null)
        private set

    var closedReason: FfiHistoryClosedReason? by mutableStateOf(null)
        private set

    var isClosed: Boolean by mutableStateOf(false)
        private set

    fun apply(delivery: TimelineDelivery) {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            when (delivery) {
                is TimelineDelivery.Initial -> {
                    rows.resetInSnapshot(delivery.snapshot.items)
                    stamp = delivery.snapshot.stamp
                    closedReason = null
                }
                is TimelineDelivery.Change ->
                    when (val event = delivery.event) {
                        is FfiTimelineEvent.Update -> {
                            rows.applyInSnapshot(event.diffs, FfiTimelineDiff::asListEdit)
                            stamp = event.stamp
                        }
                        is FfiTimelineEvent.Closed -> {
                            rows.resetInSnapshot(emptyList())
                            stamp = null
                            closedReason = event.reason
                        }
                    }
            }
        }
    }

    /**
     * Main-owner retirement does not invent an SDK terminal reason or invalidate old read stamps.
     */
    override fun close() {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            rows.resetInSnapshot(emptyList())
            stamp = null
            isClosed = true
        }
    }
}

sealed interface TimelineReadingDelivery {
    data class Initial(val state: FfiTimelineReadingState) : TimelineReadingDelivery

    data class Change(val event: FfiTimelineReadingEvent) : TimelineReadingDelivery
}

/** Reading overlays have their own collection and never rebuild the content row list. */
fun FfiTimeline.readingDeliveries(): Flow<TimelineReadingDelivery> =
    sdkObservation(
        open = { subscribeReading() },
        initial = { TimelineReadingDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(TimelineReadingDelivery::Change) },
        cancel = { it.cancel() },
    )
