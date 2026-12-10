@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.ExperimentalFoundationApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.generated.*

/** Original pins sheet, refreshing and rendering only the shared channel-pin publication. */
@Composable
internal fun SdkPinnedMessages(
    owner: SdkSessionOwner,
    target: SdkConversationTarget,
    members: List<FfiMemberItem>,
    interactions: SdkMessageInteractions,
    onDismiss: () -> Unit,
    onOpen: (FfiTimelineOpen) -> Unit,
    onProfile: (String) -> Unit,
    onExternal: (FfiExternalAuthor, FfiAvatarOwner?) -> Unit,
    onSticker: (String) -> Unit,
    covered: Boolean,
) {
    val pins = rememberSdkPins(owner, target.id)
    val messages = (pins.value as? FfiPinsState.Known)?.messages
    val connection by rememberConversationConnection(owner)
    val list = rememberLazyListState(cacheWindow = remember { LazyLayoutCacheWindow(2f, 2f) })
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
    val lifecycle by LocalLifecycleOwner.current.lifecycle.currentStateFlow.collectAsState()
    val focused = LocalWindowInfo.current.isWindowFocused
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        Column(
            Modifier.fillMaxWidth()
                .fillMaxHeight(.9f)
                .navigationBarsPadding()
                .testTag("pinned-messages")
        ) {
            Row(
                Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(ui(R.string.pinned_messages), style = MaterialTheme.typography.titleLarge)
                    Text(
                        target.title,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                if (pins.loading)
                    CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                IconButton(onClick = onDismiss) {
                    Icon(Icons.Outlined.Close, ui(R.string.close_pinned_messages))
                }
            }
            if ((pins.failure || pins.closed) && !pins.loading)
                Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        ui(R.string.couldn_t_load_pins_try_again),
                        Modifier.weight(1f),
                        color = MaterialTheme.colorScheme.error,
                    )
                    if (!pins.closed) TextButton(onClick = pins::retry) { Text(ui(R.string.retry)) }
                }
            if (connection?.state != FfiConnectionState.Online)
                Text(
                    ui(R.string.offline_showing_saved_pins),
                    Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            if (!pins.loading && messages?.isEmpty() == true && !pins.failure)
                EmptyState(ui(R.string.no_pinned_messages_yet), ui(R.string.pins_empty_description))
            LazyColumn(
                state = list,
                modifier = Modifier.weight(1f).fillMaxWidth().testTag("pinned-message-list"),
                contentPadding = PaddingValues(8.dp),
            ) {
                items(messages.orEmpty(), key = { "pin/${it.snapshot().id}" }) { message ->
                    val original = message.snapshot()
                    val id = original.id
                    val source = pins.source
                    if (id != null && source != null) {
                        val row = "pin/$id"
                        CompositionLocalProvider(
                            LocalMediaRowId provides row,
                            LocalTimelineMediaVisible provides
                                (row in visible &&
                                    !covered &&
                                    focused &&
                                    lifecycle.isAtLeast(Lifecycle.State.RESUMED)),
                        ) {
                            SdkMessageResultCard(
                                owner,
                                message,
                                "",
                                members,
                                true,
                                onOpen = {
                                    onDismiss()
                                    onOpen(
                                        original.createdAt?.let {
                                            FfiTimelineOpen.Focused(FfiHistoryCursor(it, id))
                                        } ?: FfiTimelineOpen.FocusedAt(id)
                                    )
                                },
                                onActions = {
                                    interactions.menu(
                                        message,
                                        { source.observeSourceMessage(message) },
                                        result = true,
                                    )
                                },
                                onProfile,
                                onExternal,
                                onSticker,
                                { source.observeSourceMessage(message) },
                                "pin-$id",
                            )
                        }
                    }
                }
            }
        }
    }
}
