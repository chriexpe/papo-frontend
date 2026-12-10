@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ArrowDownward
import androidx.compose.material.icons.outlined.HourglassEmpty
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.TimelineState
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Native page requests and reading buttons; SDK observations own coverage and read state. */
@Composable
internal fun ConversationPaging(
    sessionOwner: SdkSessionOwner,
    timeline: FfiTimeline,
    rows: TimelineState,
    list: LazyListState,
    ready: Boolean,
    onFailure: () -> Unit,
) {
    val scope = rememberSdkSurfaceScope(sessionOwner)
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
    mentions: FfiUnreadCount?,
    onMentions: () -> Unit,
    showLatest: Boolean,
    clearCatchUp: Boolean,
    firstArrival: Boolean,
    onCatchUp: () -> Unit,
    onClearCatchUp: () -> Unit,
    onArrivals: () -> Unit,
) {
    val catchUp = LocalClientPreferences.current.catchUpHourglass && reading?.catchUp != null
    val count = reading?.arrivals?.count ?: 0uL
    Column(
        modifier,
        horizontalAlignment = Alignment.End,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val mentionLabel =
            sdkMentionLabel(mentions)?.let { label ->
                if (label.removeSuffix("+").toULongOrNull()?.let { it > 99uL } == true) "99+"
                else label
            }
        if (mentionLabel != null)
            BadgedBox(
                badge = {
                    if (mentionLabel != "1")
                        Badge(Modifier.testTag("mention-count")) { Text(mentionLabel) }
                }
            ) {
                GlassPill(radius = 18) {
                    IconButton(
                        onClick = onMentions,
                        modifier = Modifier.size(48.dp).testTag("mention-shortcut"),
                    ) {
                        Icon(
                            Icons.Outlined.Notifications,
                            "${ui(R.string.sdk_mention_navigation_unavailable)} · $mentionLabel",
                        )
                    }
                }
            }
        if (catchUp)
            GlassPill(radius = 18) {
                IconButton(
                    enabled = !busy && reading?.catchUp?.seeking != true,
                    onClick = onCatchUp,
                    modifier = Modifier.size(48.dp).testTag("hourglass-shortcut"),
                ) {
                    Icon(
                        Icons.Outlined.HourglassEmpty,
                        ui(R.string.go_to_oldest_unread_message_in_catch_up_block),
                    )
                }
            }
        if (showLatest || count > 0uL)
            BadgedBox(
                badge = {
                    if (count > 0uL)
                        Badge(Modifier.testTag("latest-count")) {
                            Text(if (count > 99uL) "99+" else count.toString())
                        }
                }
            ) {
                GlassPill(Modifier.testTag("latest-messages"), radius = 18) {
                    IconButton(
                        enabled = !busy,
                        onClick = if (catchUp && clearCatchUp) onClearCatchUp else onArrivals,
                        modifier = Modifier.size(48.dp),
                    ) {
                        Icon(
                            Icons.Outlined.ArrowDownward,
                            ui(
                                if (catchUp && clearCatchUp) R.string.clear_catch_up_block
                                else if (count > 0uL && firstArrival)
                                    R.string.go_to_first_new_message
                                else R.string.latest_messages
                            ),
                        )
                    }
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

/** Original compact opening/catch-up bar above the composer. */
@Composable
internal fun ConversationOpeningIndicator(
    catchUp: Boolean,
    modifier: Modifier,
    cancel: () -> Unit,
) {
    GlassPill(modifier, radius = 24) {
        Row(
            Modifier.padding(start = 16.dp, end = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
            Text(
                ui(
                    if (catchUp) R.string.loading_earlier_unread_messages
                    else R.string.opening_original_message
                ),
                Modifier.weight(1f),
                style = MaterialTheme.typography.bodySmall,
            )
            TextButton(onClick = cancel) { Text(ui(R.string.cancel)) }
        }
    }
}
