package io.github.chriexpe.papo.compose

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.flow.distinctUntilChanged

/**
 * Reports the message rows the person could actually see (half of a row, or 48 dp of a tall one) to
 * the window, with the stamp they were shown in, while the screen is resumed and [canReport] allows
 * it. A pause makes the next report discontinuous. The settled first visible message is [onSettled]
 * with its offset in pixels, for the saved reading position.
 */
@Composable
internal fun ReportReading(
    window: ConversationWindow?,
    list: LazyListState,
    canReport: () -> Boolean,
    onReported: () -> Unit,
    onSettled: suspend (messageId: String, offsetPx: Int) -> Unit,
) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val density = LocalDensity.current
    val reported by rememberUpdatedState(onReported)
    val settled by rememberUpdatedState(onSettled)
    LaunchedEffect(window) {
        val current = window ?: return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            var continuous = false
            snapshotFlow {
                val layout = list.layoutInfo
                val height =
                    (layout.viewportSize.height -
                            layout.beforeContentPadding -
                            layout.afterContentPadding)
                        .coerceAtLeast(0)
                val exposed =
                    layout.visibleItemsInfo
                        .filter { row ->
                            val shown =
                                (minOf(row.offset + row.size, height) - maxOf(row.offset, 0))
                                    .coerceAtLeast(0)
                            shown >=
                                minOf(row.size / 2, with(density) { 48.dp.roundToPx() })
                                    .coerceAtLeast(1)
                        }
                        .mapNotNull { (it.key as? String)?.takeIf(::isMessageKey) }
                val anchor =
                    if (!list.isScrollInProgress)
                        layout.visibleItemsInfo
                            .firstOrNull { (it.key as? String) in exposed }
                            ?.let { it.key as String to -it.offset }
                    else null
                Triple(exposed, canReport(), anchor)
            }
                .distinctUntilChanged()
                .collect { (ids, allowed, anchor) ->
                    if (!allowed) {
                        continuous = false
                        return@collect
                    }
                    current.reportVisible(ids, continuous)
                    continuous = true
                    reported()
                    anchor?.let { (id, offset) -> settled(id, offset) }
                }
        }
    }
}
