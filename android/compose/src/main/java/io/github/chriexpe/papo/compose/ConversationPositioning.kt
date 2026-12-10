package io.github.chriexpe.papo.compose

import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.withFrameNanos
import com.papo.sdk.generated.FfiTimelineItem

/**
 * Places the list for the viewport's [phase] once the window's rows allow it: the saved place (or
 * the newest) when restoring, a jump's message brought fully into view, or the newest message on
 * the way back to it. Each step reports to the viewport reducer through [dispatch].
 */
@Composable
internal fun PositionRows(
    window: ConversationWindow?,
    rows: List<FfiTimelineItem>,
    list: LazyListState,
    phase: ViewportPhase,
    restoreAnchor: String?,
    restoreOffsetPx: Int,
    windowOpen: Boolean,
    live: Boolean,
    nearBottom: () -> Boolean,
    dispatch: (ViewportEvent) -> Unit,
    onLanded: (String) -> Unit,
) {
    fun indexOf(id: String) =
        (0 until rows.size).firstOrNull { rows.newestFirst(it).messageId() == id }
    LaunchedEffect(window, rows.size, phase) {
        window ?: return@LaunchedEffect
        when (phase) {
            ViewportPhase.Restoring -> {
                if (restoreAnchor != null) {
                    val index = indexOf(restoreAnchor)
                    if (index == null) {
                        // The saved message is not in this window: start at the newest.
                        if (rows.isNotEmpty() && windowOpen) list.scrollToItem(0)
                        else return@LaunchedEffect
                    } else list.scrollToItem(index, restoreOffsetPx)
                } else list.scrollToItem(0)
                withFrameNanos {}
                dispatch(ViewportEvent.Restored(nearBottom() && live))
            }
            is ViewportPhase.Navigating -> {
                val index = indexOf(phase.target) ?: return@LaunchedEffect
                val layout = list.layoutInfo
                val available =
                    (layout.viewportSize.height -
                            layout.beforeContentPadding -
                            layout.afterContentPadding)
                        .coerceAtLeast(1)
                val item = layout.visibleItemsInfo.firstOrNull { it.index == index }
                if (item == null) list.animateScrollToItem(index, -available / 3)
                else if (item.size <= available) {
                    val distance =
                        when {
                            item.offset < 0 -> item.offset
                            item.offset + item.size > available ->
                                item.offset + item.size - available
                            else -> 0
                        }
                    if (distance != 0) list.animateScrollBy(distance.toFloat())
                }
                dispatch(ViewportEvent.Positioned(phase.serial))
                onLanded(phase.target)
            }
            ViewportPhase.ReturningToLatest ->
                if (live && rows.isNotEmpty()) {
                    withFrameNanos {}
                    try {
                        list.animateScrollToItem(0)
                    } finally {
                        dispatch(ViewportEvent.Settled)
                    }
                }
            is ViewportPhase.Free -> {}
        }
    }
}
