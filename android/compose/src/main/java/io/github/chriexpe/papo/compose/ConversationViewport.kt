package io.github.chriexpe.papo.compose

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.papo.sdk.TimelineState
import com.papo.sdk.generated.FfiReadingPosition
import com.papo.sdk.generated.FfiTimeline
import com.papo.sdk.generated.FfiTimelineException
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineStamp
import com.papo.sdk.generated.FfiVisibilityContinuity
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

/** One measured native row. SDK stamps and visibility policy are supplied separately. */
internal data class MeasuredMessage(val id: String, val offsetPx: Int, val heightPx: Int)

/** Native visibility threshold; prefetch and rows under an opaque overlay never contribute. */
internal fun visibleMessages(
    rows: List<MeasuredMessage>,
    viewportHeightPx: Int,
    minimumExposurePx: Int,
): List<String> =
    rows
        .filter { row ->
            val shown =
                (minOf(row.offsetPx + row.heightPx, viewportHeightPx) - maxOf(row.offsetPx, 0))
                    .coerceAtLeast(0)
            shown >= minOf(row.heightPx / 2, minimumExposurePx).coerceAtLeast(1)
        }
        .map { it.id }

private data class VisiblePublication(
    val stamp: FfiTimelineStamp?,
    val ids: List<String>,
    val position: FfiReadingPosition?,
    val allowed: Boolean,
)

/**
 * Reports only a resumed, uncovered, restored viewport using its applied SDK image. This owns no
 * reading cursor, retry job or position store; durable work is handed directly to the original SDK.
 */
@Composable
internal fun ConversationViewport(
    sessionOwner: SdkSessionOwner,
    channelId: String,
    timeline: FfiTimeline,
    state: TimelineState,
    list: LazyListState,
    ready: Boolean,
    covered: Boolean,
    onFailure: () -> Unit,
) {
    val session = sessionOwner.session
    val scope = rememberSdkSurfaceScope(sessionOwner)
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val exposurePx = with(LocalDensity.current) { 48.dp.roundToPx() }
    val window = LocalWindowInfo.current
    val isReady by rememberUpdatedState(ready)
    val isCovered by rememberUpdatedState(covered)
    val failure by rememberUpdatedState(onFailure)
    DisposableEffect(session, channelId, timeline, state, list, lifecycle, exposurePx, window) {
        val observation = scope.launch {
            lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
                var previousIds = emptySet<String>()
                snapshotFlow {
                    val layout = list.layoutInfo
                    val rows = state.rows.items
                    val measured =
                        layout.visibleItemsInfo.mapNotNull { item ->
                            val current = rows.getOrNull(rows.lastIndex - item.index)
                            // A diff can precede the next native layout. Only matching measured
                            // identities
                            // belong to this applied image; a prior layout never supplies a new
                            // row's
                            // ID.
                            if (current is FfiTimelineItem.Message && current.id == item.key) {
                                MeasuredMessage(current.id, item.offset, item.size)
                            } else null
                        }
                    val height =
                        (layout.viewportSize.height -
                                layout.beforeContentPadding -
                                layout.afterContentPadding)
                            .coerceAtLeast(0)
                    val ids = visibleMessages(measured, height, exposurePx)
                    val anchor =
                        if (!list.isScrollInProgress) measured.firstOrNull { it.id in ids }
                        else null
                    VisiblePublication(
                        stamp = state.stamp,
                        ids = ids,
                        position = anchor?.let { FfiReadingPosition(it.id, -it.offsetPx.toLong()) },
                        allowed =
                            isReady &&
                                window.isWindowFocused &&
                                !isCovered &&
                                !state.isClosed &&
                                state.closedReason == null &&
                                layout.totalItemsCount == rows.size,
                    )
                }
                    .distinctUntilChanged()
                    .collect { publication ->
                        val stamp = publication.stamp
                        if (!publication.allowed || stamp == null || publication.ids.isEmpty()) {
                            previousIds = emptySet()
                            return@collect
                        }
                        try {
                            timeline.reportVisible(
                                stamp,
                                publication.ids,
                                if (publication.ids.any { it in previousIds })
                                    FfiVisibilityContinuity.CONTINUOUS
                                else FfiVisibilityContinuity.DISCONTINUOUS,
                            )
                            previousIds = publication.ids.toSet()
                            publication.position?.let { session.saveReadingPosition(channelId, it) }
                        } catch (cancellation: CancellationException) {
                            throw cancellation
                        } catch (_: FfiTimelineException.StaleSnapshot) {
                            // A newer publication invalidates this evidence. Its own layout
                            // supplies
                            // the
                            // next report; there is no timer or replay of stale IDs.
                            previousIds = emptySet()
                        } catch (_: Exception) {
                            previousIds = emptySet()
                            failure()
                        }
                    }
            }
        }
        onDispose { observation.cancel() }
    }
}
