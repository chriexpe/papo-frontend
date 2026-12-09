package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.TimelineState
import com.papo.sdk.collectWhileActive
import com.papo.sdk.deliveries
import com.papo.sdk.generated.FfiHistoryGap
import com.papo.sdk.generated.FfiTimeline
import com.papo.sdk.generated.FfiTimelineDirection
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineReadingState
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Stable native keys for the rows supplied in SDK order; no history reconstruction. */
internal fun FfiTimelineItem.nativeKey(index: Int): String =
    when (this) {
        is FfiTimelineItem.Message -> id
        is FfiTimelineItem.LocalEcho -> "local:$id"
        is FfiTimelineItem.Date -> "date:$beforeMessageId"
        is FfiTimelineItem.Unread -> "unread:$beforeMessageId"
        is FfiTimelineItem.Gap -> "gap:${gap.direction}:${gap.cursor.createdAt}:${gap.cursor.id}"
        is FfiTimelineItem.Loading -> "loading:$direction"
        FfiTimelineItem.Unsupported -> "unsupported:$index"
    }

/**
 * Applies the SDK's atomic timeline deliveries to its existing Android adapter. Rendering and
 * viewport evidence use that same image; reading is collected independently by the native viewport.
 */
@Composable
internal fun ConversationHistory(
    timeline: FfiTimeline,
    state: TimelineState,
    list: LazyListState,
    contentPadding: PaddingValues,
    reading: State<FfiTimelineReadingState?>,
    modifier: Modifier = Modifier,
    onFailure: () -> Unit,
    followNewMessages: Boolean,
    message:
        @Composable
        (FfiTimelineItem.Message, FfiTimelineItem.Message?, FfiTimelineItem.Message?) -> Unit,
    outgoing: @Composable (FfiTimelineItem.LocalEcho) -> Unit,
) {
    val owner = LocalLifecycleOwner.current
    val follow by rememberUpdatedState(followNewMessages)
    val failure by rememberUpdatedState(onFailure)
    DisposableEffect(timeline, state, list, owner) {
        val observation =
            timeline.deliveries().collectWhileActive(owner, onFailure = { failure() }) { delivery ->
                val atBottom =
                    follow &&
                        !list.isScrollInProgress &&
                        list.firstVisibleItemIndex == 0 &&
                        list.firstVisibleItemScrollOffset == 0
                val previousTail =
                    state.rows.items.lastOrNull()?.nativeKey(state.rows.items.lastIndex)
                state.apply(delivery)
                val tail = state.rows.items.lastOrNull()?.nativeKey(state.rows.items.lastIndex)
                // Keep native follow intent across append; otherwise LazyColumn's stable keys
                // preserve the reader's existing anchor when older rows or media change.
                if (atBottom && tail != null && tail != previousTail) list.requestScrollToItem(0)
            }
        onDispose { observation.cancel() }
    }
    val visible by
        remember(list) {
            derivedStateOf {
                list.layoutInfo.let { layout ->
                    layout.visibleItemsInfo
                        .filter {
                            it.offset < layout.viewportEndOffset &&
                                it.offset + it.size > layout.viewportStartOffset
                        }
                        .map { it.key }
                        .toSet()
                }
            }
        }
    val mediaEnabled = LocalTimelineMediaVisible.current
    Box(modifier.fillMaxSize()) {
        LazyColumn(
            modifier = Modifier.fillMaxSize().testTag("message-list"),
            state = list,
            reverseLayout = true,
            contentPadding = contentPadding,
        ) {
            // The SDK stores chronological order. Indexing backwards is only the native list's
            // reverse-layout convention; it does not copy, sort or merge shared rows.
            items(
                count = state.rows.items.size,
                key = { reverseIndex ->
                    val index = state.rows.items.lastIndex - reverseIndex
                    state.rows.items[index].nativeKey(index)
                },
                contentType = { reverseIndex ->
                    state.rows.items[state.rows.items.lastIndex - reverseIndex]::class
                },
            ) { reverseIndex ->
                val index = state.rows.items.lastIndex - reverseIndex
                val item = state.rows.items[index]
                val rowKey = item.nativeKey(index)
                CompositionLocalProvider(
                    LocalMediaRowId provides rowKey,
                    LocalTimelineMediaVisible provides (mediaEnabled && rowKey in visible),
                ) {
                    when (item) {
                        is FfiTimelineItem.Message ->
                            message(
                                item,
                                state.rows.items.getOrNull(index - 1) as? FfiTimelineItem.Message,
                                state.rows.items.getOrNull(index + 1) as? FfiTimelineItem.Message,
                            )
                        is FfiTimelineItem.LocalEcho -> outgoing(item)
                        is FfiTimelineItem.Gap -> HistoryGapRow(item.gap) { timeline.fillGap(it) }
                        is FfiTimelineItem.Loading ->
                            Row(
                                Modifier.fillMaxWidth().padding(16.dp),
                                horizontalArrangement = Arrangement.Center,
                            ) {
                                CircularProgressIndicator(Modifier.size(24.dp))
                            }
                        is FfiTimelineItem.Date -> {
                            val label =
                                remember(item.day, AppLanguage.locale) {
                                    LocalDate.ofEpochDay(item.day)
                                        .format(
                                            DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM)
                                                .withLocale(AppLanguage.locale)
                                        )
                                }
                            Text(
                                label,
                                modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
                                style = MaterialTheme.typography.labelMedium,
                                textAlign = TextAlign.Center,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        is FfiTimelineItem.Unread -> Unit
                        FfiTimelineItem.Unsupported ->
                            Text(
                                ui(R.string.conversation_unavailable),
                                Modifier.fillMaxWidth().padding(16.dp),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                    }
                }
            }
        }
        ConversationReadMarkers(list, state, reading, contentPadding)
    }
}

/** A visible coverage gap remains a gap after failure; only an explicit press retries its owner. */
@Composable
internal fun HistoryGapRow(gap: FfiHistoryGap, load: suspend (FfiHistoryGap) -> Unit) {
    val scope = rememberCoroutineScope()
    var loading by remember(gap) { mutableStateOf(false) }
    var failed by remember(gap) { mutableStateOf(false) }
    Column(
        modifier = Modifier.fillMaxWidth().padding(12.dp).testTag("history-gap-${gap.cursor.id}"),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            ui(if (failed) R.string.sdk_history_gap_failed else R.string.sdk_history_gap),
            style = MaterialTheme.typography.bodySmall,
            color =
                if (failed) MaterialTheme.colorScheme.error
                else MaterialTheme.colorScheme.onSurfaceVariant,
        )
        TextButton(
            enabled = !loading,
            onClick = {
                loading = true
                failed = false
                scope.launch {
                    try {
                        load(gap)
                    } catch (cancellation: CancellationException) {
                        throw cancellation
                    } catch (_: Exception) {
                        failed = true
                    } finally {
                        loading = false
                    }
                }
            },
        ) {
            if (loading) {
                CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
            } else {
                Text(
                    ui(
                        if (failed) R.string.retry
                        else if (gap.direction == FfiTimelineDirection.OLDER)
                            R.string.load_earlier_messages
                        else R.string.load_later_messages
                    )
                )
            }
        }
    }
}
