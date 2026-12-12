package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.setValue
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.TimelineReadingDelivery
import com.papo.sdk.TimelineState
import com.papo.sdk.collectWhileActive
import com.papo.sdk.deliveries
import com.papo.sdk.generated.FfiHistoryClosedReason
import com.papo.sdk.generated.FfiHistoryFailure
import com.papo.sdk.generated.FfiHistoryGap
import com.papo.sdk.generated.FfiTimeZone
import com.papo.sdk.generated.FfiTimeline
import com.papo.sdk.generated.FfiTimelineConfig
import com.papo.sdk.generated.FfiTimelineDirection
import com.papo.sdk.generated.FfiTimelineException
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineOpen
import com.papo.sdk.generated.FfiTimelineReadingEvent
import com.papo.sdk.generated.FfiTimelineReadingState
import com.papo.sdk.generated.FfiVisibilityContinuity
import com.papo.sdk.readingDeliveries
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Job

/** Messages per history page, as desktop pages. */
private const val PAGE_SIZE: UByte = 50u

/** Bounded SDK publications held for a slow collector before its Reset. */
private const val SUBSCRIBER_CAPACITY: UInt = 64u

internal fun timelineConfig() =
    FfiTimelineConfig(
        PAGE_SIZE,
        SUBSCRIBER_CAPACITY,
        FfiTimeZone.Iana(java.time.ZoneId.systemDefault().id),
    )

/**
 * One open SDK timeline window of one channel and its Compose image: the rows with their applied
 * reading stamp, the separate reading overlay, and which history edges are known exhausted. A jump,
 * a return to latest or a catch-up is a new window; this one is released when it closes.
 */
@Stable
internal class ConversationWindow(
    val scope: AccountScope,
    val channelId: String,
    private val timeline: FfiTimeline,
    owner: LifecycleOwner,
) : AutoCloseable {
    val rows = TimelineState()
    var reading by mutableStateOf<FfiTimelineReadingState?>(null)
        private set

    /** Why the SDK closed this window (channel deleted, access lost…); null while open. */
    var closed by mutableStateOf<FfiHistoryClosedReason?>(null)
        private set

    var olderExhausted by mutableStateOf(false)
        private set

    var newerExhausted by mutableStateOf(false)
        private set

    var loadingOlder by mutableStateOf(false)
        private set

    var loadingNewer by mutableStateOf(false)
        private set

    private var released = false

    // Rows keep their identity across ordinary SDK edits, so each row's presentation is built
    // once; entries leave with the rows that made them.
    private val items = java.util.WeakHashMap<FfiTimelineItem, MessageItem?>()

    /** The presentation of a message row, built once per SDK row; null for other rows. */
    fun item(row: FfiTimelineItem): MessageItem? =
        if (row.messageId() == null) null else items.getOrPut(row) { scope.rowItem(row) }

    private val collections: List<Job> =
        listOf(
            timeline.deliveries().collectWhileActive(owner, onFailure = {}) {
                if (!released) rows.apply(it)
                rows.closedReason?.let { reason -> closed = reason }
            },
            timeline.readingDeliveries().collectWhileActive(owner, onFailure = {}) { delivery ->
                if (released) return@collectWhileActive
                when (delivery) {
                    is TimelineReadingDelivery.Initial -> reading = delivery.state
                    is TimelineReadingDelivery.Change ->
                        when (val event = delivery.event) {
                            is FfiTimelineReadingEvent.Update -> reading = event.state
                            is FfiTimelineReadingEvent.Closed -> closed = event.reason
                        }
                }
            },
        )

    /**
     * Loads one more page toward [direction] unless one is already loading or that edge is
     * exhausted. Failures leave the edge open for a later attempt; nothing is retried here.
     */
    suspend fun paginate(direction: FfiTimelineDirection) {
        val older = direction == FfiTimelineDirection.OLDER
        if (
            released ||
                (if (older) loadingOlder || olderExhausted else loadingNewer || newerExhausted)
        )
            return
        if (older) loadingOlder = true else loadingNewer = true
        try {
            val page = timeline.paginate(direction)
            if (!page.hasMore) {
                if (older) olderExhausted = true else newerExhausted = true
            }
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {} finally {
            if (older) loadingOlder = false else loadingNewer = false
        }
    }

    /** The gap being filled now; one fill runs at a time, as desktop does. */
    var filling by mutableStateOf<String?>(null)
        private set

    /** Gaps whose fill failed, by cursor id: they show Retry instead of filling themselves. */
    var failedGaps by mutableStateOf<Set<String>>(emptySet())
        private set

    /**
     * Fills a gap that came near the visible rows, unless another fill runs or this one failed.
     * Gaps fill themselves as the reader nears them (design §3); only a failed one waits for Retry.
     */
    suspend fun fillNear(gap: FfiHistoryGap) {
        val id = gap.cursor.id
        if (filling != null || id in failedGaps || released) return
        filling = id
        try {
            timeline.fillGap(gap)
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            failedGaps = failedGaps + id
        } finally {
            filling = null
        }
    }

    /** Retry on a failed gap: it fills itself again once it is near. */
    fun retryGap(cursorId: String) {
        failedGaps = failedGaps - cursorId
    }

    /**
     * Reports the messages the person actually saw, with the stamp of the rows they were shown in.
     * A stale or foreign stamp is refused by the SDK; a refusal changes nothing here.
     */
    suspend fun reportVisible(ids: List<String>, continuous: Boolean) {
        val stamp = rows.stamp ?: return
        if (released || ids.isEmpty()) return
        try {
            timeline.reportVisible(
                stamp,
                ids,
                if (continuous) FfiVisibilityContinuity.CONTINUOUS
                else FfiVisibilityContinuity.DISCONTINUOUS,
            )
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {}
    }

    /**
     * Starts this window's catch-up seek; the SDK builds the window positioned at the oldest unread
     * message of the catch-up block.
     */
    suspend fun seekCatchUp(): FfiTimeline = timeline.seekCatchUp(timelineConfig()).finish()

    /** Clears this window's catch-up block (the second press of Latest). */
    suspend fun clearCatchUp() {
        if (released) return
        runCatching { timeline.clearCatchUp() }
    }

    override fun close() {
        if (released) return
        released = true
        collections.forEach { it.cancel() }
        rows.close()
        timeline.release()
    }
}

/**
 * What the latest window request gave. [request] is the request it answers; until a newer request
 * is answered, the previous window stays shown (and alive, so a catch-up seek can finish from it).
 */
internal sealed interface WindowOpening {
    val request: Int

    data class Opening(override val request: Int) : WindowOpening

    /**
     * [live] and [anchor] say what the SDK actually opened, which a fallback can change: a saved
     * place too far back opens focused, a missing one opens at the newest. [failedRequest] is a
     * later request the SDK refused while this window stayed shown.
     */
    data class Open(
        val window: ConversationWindow,
        override val request: Int,
        val live: Boolean,
        val anchor: String?,
        val failedRequest: Int? = null,
    ) : WindowOpening

    /** The SDK closed or refused the window; [reason] is null when it gave no closed reason. */
    data class Refused(val reason: FfiHistoryClosedReason?, override val request: Int) :
        WindowOpening
}

/**
 * Opens a timeline window for [opening] once the channel's capabilities allow it. When the SDK
 * cannot yet verify access, it waits for the next capability publication before trying again, as
 * the SDK asks. A saved anchor too far for a live window opens focused there, and one that is gone
 * opens at the newest, as desktop does. A new [request] opens a new window; the previous one is
 * released only once the new one is ready.
 */
@Composable
internal fun rememberConversationWindow(
    scope: AccountScope,
    channelId: String,
    opening: FfiTimelineOpen,
    request: Int,
    seek: (suspend () -> FfiTimeline)? = null,
): WindowOpening {
    val owner = LocalLifecycleOwner.current
    val result by
        produceState<WindowOpening>(WindowOpening.Opening(request), scope, channelId, request) {
            // Subscribed before the first attempt so no publication between them is missed.
            val capabilities = scope.session.observeCapabilities(channelId)
            // What was opened in the end: a catch-up window is not live until it reaches the head.
            var opened: FfiTimelineOpen? = null
            suspend fun open(at: FfiTimelineOpen): FfiTimeline =
                try {
                    seek?.invoke()
                        ?: scope.session.openTimeline(channelId, at, timelineConfig()).also {
                            opened = at
                        }
                } catch (failure: FfiTimelineException.AnchorTooFar) {
                    val anchor = (at as? FfiTimelineOpen.LiveAt)?.messageId ?: throw failure
                    open(FfiTimelineOpen.FocusedAt(anchor))
                } catch (failure: FfiTimelineException.AnchorDeleted) {
                    if (at is FfiTimelineOpen.Live) throw failure else open(FfiTimelineOpen.Live)
                } catch (failure: FfiTimelineException.FocusMissing) {
                    if (at is FfiTimelineOpen.Live) throw failure else open(FfiTimelineOpen.Live)
                }
            try {
                while (true) {
                    try {
                        val timeline = open(opening)
                        val at = opened
                        value =
                            WindowOpening.Open(
                                ConversationWindow(scope, channelId, timeline, owner),
                                request,
                                live = at is FfiTimelineOpen.Live || at is FfiTimelineOpen.LiveAt,
                                anchor =
                                    when (at) {
                                        is FfiTimelineOpen.LiveAt -> at.messageId
                                        is FfiTimelineOpen.FocusedAt -> at.messageId
                                        else -> null
                                    },
                            )
                        return@produceState
                    } catch (cancellation: CancellationException) {
                        throw cancellation
                    } catch (failure: FfiTimelineException.History) {
                        when (val reason = failure.reason) {
                            // Access not verified yet: try again after the next publication.
                            is FfiHistoryFailure.Unverified,
                            is FfiHistoryFailure.AccessUnknown ->
                                if (capabilities.next() == null) {
                                    value = refusal(value, null, request)
                                    return@produceState
                                }
                            is FfiHistoryFailure.Closed -> {
                                value = refusal(value, reason.reason, request)
                                return@produceState
                            }
                            else -> {
                                // The kind only: a reason names no message or person.
                                android.util.Log.i(
                                    "Papo",
                                    "window refused: ${reason::class.simpleName}",
                                )
                                value = refusal(value, null, request)
                                return@produceState
                            }
                        }
                    } catch (failure: Exception) {
                        android.util.Log.i("Papo", "window refused: ${failure::class.simpleName}")
                        value = refusal(value, null, request)
                        return@produceState
                    }
                }
            } finally {
                capabilities.cancel()
                capabilities.close()
            }
        }
    val window = (result as? WindowOpening.Open)?.window
    DisposableEffect(window) { onDispose { window?.close() } }
    return result
}

/** A refused request keeps a window that is already shown; only a first open shows refusal. */
private fun refusal(
    shown: WindowOpening,
    reason: FfiHistoryClosedReason?,
    request: Int,
): WindowOpening =
    if (shown is WindowOpening.Open) shown.copy(failedRequest = request)
    else WindowOpening.Refused(reason, request)
