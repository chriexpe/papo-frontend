@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.HourglassTop
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.papo.sdk.TimelineState
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Native page requests and reading buttons; SDK observations own coverage and read state. */
@Composable
internal fun ConversationPaging(
    timeline: FfiTimeline,
    rows: TimelineState,
    list: LazyListState,
    ready: Boolean,
    onFailure: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var older by remember { mutableStateOf(true) }
    var newer by remember { mutableStateOf(true) }
    var loading by remember { mutableStateOf(false) }
    var failedDirection by remember { mutableStateOf<FfiTimelineDirection?>(null) }
    fun load(direction: FfiTimelineDirection) {
        loading = true
        scope.launch {
            try {
                val page = timeline.paginate(direction)
                if (direction == FfiTimelineDirection.OLDER) older = page.hasMore
                else newer = page.hasMore
                failedDirection = null
            } catch (_: FfiTimelineException.Busy) {
                // An SDK-owned page/gap operation already exists; its rows show progress.
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                failedDirection = direction
                onFailure()
            } finally {
                loading = false
            }
        }
    }
    HistoryPrefetch(
        list,
        "sdk",
        ready && failedDirection == null,
        older,
        newer,
        loading || rows.rows.items.any { it is FfiTimelineItem.Loading },
        loadOlder = { load(FfiTimelineDirection.OLDER) },
        loadNewer = { load(FfiTimelineDirection.NEWER) },
    )
    // Failure disables automatic prefetch. Explicit user action retries only this window.
    failedDirection?.let { direction ->
        TextButton(enabled = !loading, onClick = { load(direction) }) { Text(ui(R.string.retry)) }
    }
}

@Composable
internal fun ConversationReadingButtons(
    reading: FfiTimelineReadingState?,
    busy: Boolean,
    modifier: Modifier,
    showLatest: Boolean,
    onCatchUp: () -> Unit,
    onClearCatchUp: () -> Unit,
    onArrivals: () -> Unit,
) {
    Column(
        modifier,
        horizontalAlignment = Alignment.End,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (reading?.catchUp != null)
            GlassPill {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(enabled = !busy && !reading.catchUp!!.seeking, onClick = onCatchUp) {
                        Icon(
                            Icons.Outlined.HourglassTop,
                            ui(R.string.go_to_oldest_unread_message_in_catch_up_block),
                        )
                    }
                    IconButton(enabled = !busy, onClick = onClearCatchUp) {
                        Icon(Icons.Outlined.Close, ui(R.string.clear_catch_up_block))
                    }
                }
            }
        if (showLatest || reading?.arrivals?.count?.let { it > 0uL } == true)
            GlassPill {
                TextButton(enabled = !busy, onClick = onArrivals) {
                    val count = reading?.arrivals?.count ?: 0uL
                    Text(
                        if (count > 0uL) ui(R.string.new_messages) + " · " + count
                        else ui(R.string.latest_messages)
                    )
                }
            }
    }
}

/** Failure offers explicit retry of the same owner or a new live window. */
@Composable
internal fun HistoryWindowFailure(
    anchorMissing: Boolean,
    modifier: Modifier,
    retry: () -> Unit,
    latest: () -> Unit,
) {
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
        Text(
            ui(
                if (anchorMissing) R.string.sdk_history_anchor_missing
                else R.string.conversation_unavailable
            )
        )
        Row {
            TextButton(onClick = retry) { Text(ui(R.string.retry)) }
            TextButton(onClick = latest) { Text(ui(R.string.latest_messages)) }
        }
    }
}
