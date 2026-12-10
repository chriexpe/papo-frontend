package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiTimelineDirection
import com.papo.sdk.generated.FfiTimelineItem
import dev.chrisbanes.haze.hazeSource
import java.util.Date
import kotlinx.coroutines.flow.distinctUntilChanged

/** A message row's backend or local id; null for dates, gaps and markers. */
internal fun FfiTimelineItem.messageId(): String? =
    when (this) {
        is FfiTimelineItem.Message -> id
        is FfiTimelineItem.LocalEcho -> id
        else -> null
    }

/** Row keys as desktop builds them: never an index. A message keeps its plain id. */
internal fun rowKey(row: FfiTimelineItem): String =
    when (row) {
        is FfiTimelineItem.Message -> row.id
        is FfiTimelineItem.LocalEcho -> "echo/${row.id}"
        is FfiTimelineItem.Date -> "date/${row.beforeMessageId}"
        is FfiTimelineItem.Unread -> "unread"
        is FfiTimelineItem.Gap ->
            "gap/${if (row.gap.direction == FfiTimelineDirection.NEWER) "n" else "o"}/${row.gap.cursor.id}"
        is FfiTimelineItem.Loading ->
            if (row.direction == FfiTimelineDirection.NEWER) "loading-newer" else "loading-older"
        else -> "other"
    }

/**
 * Whether a list key is a backend message's: those are its UUID, while every other row (dates,
 * gaps, markers, loading rows, the empty state, local echoes) has a prefixed key.
 */
internal fun isMessageKey(key: String): Boolean =
    key.length == 36 && runCatching { java.util.UUID.fromString(key) }.isSuccess

internal fun rowType(row: FfiTimelineItem): String =
    when (row) {
        is FfiTimelineItem.Message,
        is FfiTimelineItem.LocalEcho -> "message"
        is FfiTimelineItem.Date -> "date"
        else -> "marker"
    }

/** A neighbouring row's message, for grouping and highlight joins. */
internal fun AccountScope.rowItem(row: FfiTimelineItem): MessageItem? =
    when (row) {
        is FfiTimelineItem.Message -> messageItem(row)
        is FfiTimelineItem.LocalEcho -> echoItem(row)
        else -> null
    }

/** The nearest message row from [index] toward [step], skipping the unread marker only. */
internal fun messageNeighbour(
    size: Int,
    index: Int,
    step: Int,
    rowAt: (Int) -> FfiTimelineItem,
): FfiTimelineItem? {
    var at = index + step
    while (at in 0 until size) {
        val row = rowAt(at)
        if (row !is FfiTimelineItem.Unread) return row.takeIf { it.messageId() != null }
        at += step
    }
    return null
}

/** The row at [index] of a reversed list, newest first, read from the end without a copy. */
internal fun List<FfiTimelineItem>.newestFirst(index: Int): FfiTimelineItem = this[size - 1 - index]

/**
 * The conversation's rows, newest at the bottom: messages (grouped with the one before when the
 * same author continues), day headers, history gaps and loading rows, or the empty and refused
 * states. The unread boundary is drawn over the list by the read markers.
 */
@Composable
internal fun ConversationRows(
    scope: AccountScope,
    window: ConversationWindow?,
    rows: List<FfiTimelineItem>,
    list: LazyListState,
    refused: Boolean,
    channelName: String,
    contentPadding: PaddingValues,
    highlighted: String?,
    interactive: Boolean,
    activePlayer: String?,
    interactions: TimelineInteractions,
    onBounds: (Rect) -> Unit,
    viewport: Rect,
) {
    val groupingEnabled = LocalMessageAppearance.current.grouped
    fun rowAt(index: Int) = rows.newestFirst(index)
    // A gap within a few rows of the visible ones fills itself, one at a time (desktop's rule).
    LaunchedEffect(window, list) {
        val current = window ?: return@LaunchedEffect
        snapshotFlow {
            val visible = list.layoutInfo.visibleItemsInfo
            val first = (visible.minOfOrNull { it.index } ?: 0) - GAP_AHEAD_ROWS
            val last = (visible.maxOfOrNull { it.index } ?: -1) + GAP_AHEAD_ROWS
            val shown = current.rows.rows.items
            (first.coerceAtLeast(0)..minOf(last, shown.size - 1))
                .map { shown.newestFirst(it) }
                .firstNotNullOfOrNull { row ->
                    (row as? FfiTimelineItem.Gap)?.gap?.takeIf {
                        it.cursor.id !in current.failedGaps
                    }
                }
                ?.takeIf { current.filling == null }
        }
            .distinctUntilChanged()
            .collect { gap -> if (gap != null) current.fillNear(gap) }
    }
    LazyColumn(
        state = list,
        reverseLayout = true,
        modifier =
            Modifier.fillMaxSize()
                .hazeSource(LocalHaze.current)
                .testTag("message-list")
                .onGloballyPositioned { onBounds(it.boundsInWindow()) },
        contentPadding = contentPadding,
    ) {
        if (refused)
            item("empty") {
                EmptyState(ui(R.string.couldn_t_open_conversation), "")
            }
        else if (window != null && rows.none { it.messageId() != null })
            item("empty") {
                val online = scope.connection is com.papo.sdk.generated.FfiConnectionState.Online
                EmptyState(
                    if (online) ui(R.string.the_start_of_something_good)
                    else ui(R.string.no_saved_messages_yet),
                    if (online) ui(R.string.say_hello_in_1_s, channelName)
                    else ui(R.string.messages_will_appear_when_the_server_is_reachable),
                )
            }
        items(
            count = rows.size,
            key = { rowKey(rowAt(it)) },
            contentType = { rowType(rowAt(it)) },
        ) { index ->
            when (val row = rowAt(index)) {
                is FfiTimelineItem.Message,
                is FfiTimelineItem.LocalEcho -> {
                    val message = window?.item(row) ?: return@items
                    // Reverse layout: the preceding (older) message is the next row; the
                    // unread marker between them is an overlay, not a break.
                    val olderRow = messageNeighbour(rows.size, index, +1, ::rowAt)
                    val newerRow = messageNeighbour(rows.size, index, -1, ::rowAt)
                    val older = olderRow?.let { window?.item(it) }
                    val newer = newerRow?.let { window?.item(it) }
                    val grouped = groupingEnabled && older != null && continues(older, message)
                    TimelineMessage(
                        message,
                        grouped = grouped,
                        afterMedia = grouped && older?.hasMedia == true,
                        canReply = interactive,
                        highlighted = highlighted == message.id,
                        joinPrevious =
                            message.highlightKind.isNotBlank() &&
                                older?.highlightKind == message.highlightKind,
                        joinNext =
                            message.highlightKind.isNotBlank() &&
                                newer?.highlightKind == message.highlightKind,
                        viewport = viewport,
                        mediaVisible = interactive,
                        activePlayer = activePlayer,
                        interactions = interactions,
                        showCompactTime = !grouped,
                    )
                }
                is FfiTimelineItem.Date ->
                    ConversationDateHeader(java.time.LocalDate.ofEpochDay(row.day))
                is FfiTimelineItem.Gap ->
                    if (window != null && row.gap.cursor.id in window.failedGaps)
                        HistoryGapFailed { window.retryGap(row.gap.cursor.id) }
                    // A gap fills itself as it nears; its loading row stands for it.
                    else HistoryLoadingRow()
                is FfiTimelineItem.Loading -> HistoryLoadingRow()
                // The unread boundary is drawn by the read-marker overlay below.
                else -> Spacer(Modifier.height(0.dp))
            }
        }
    }
}

/** Rows past the visible ones within which a gap fills itself. */
private const val GAP_AHEAD_ROWS = 10

@Composable
private fun HistoryLoadingRow() {
    Box(Modifier.fillMaxWidth().padding(12.dp), contentAlignment = Alignment.Center) {
        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
    }
}
