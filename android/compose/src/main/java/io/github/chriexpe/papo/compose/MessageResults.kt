@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.ExperimentalFoundationApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.generated.FfiConnectionState
import com.papo.sdk.generated.FfiDeleteAs
import com.papo.sdk.generated.FfiMessagePresentation
import com.papo.sdk.generated.FfiPinChange
import java.text.SimpleDateFormat
import java.util.Date

/**
 * Media in a list of standalone messages (pins, search) plays and opens the viewer as in the
 * conversation, with its own player, viewer and visibility, paused while covered.
 */
@Composable
internal fun MessageResultsMediaHost(
    list: LazyListState,
    keys: List<String>,
    sessionKey: String = "",
    content: @Composable (String?, (String?) -> Unit, Set<String>) -> Unit,
) {
    val registry = remember(sessionKey) { MediaVisibilityRegistry() }
    val bookmarks = remember(sessionKey) { PlaybackBookmarks() }
    var active by remember(sessionKey) { mutableStateOf<String?>(null) }
    var viewed by remember(sessionKey) { mutableStateOf<ViewerMedia?>(null) }
    var bounds by remember { mutableStateOf(Rect.Zero) }
    val lifecycle by LocalLifecycleOwner.current.lifecycle.currentStateFlow.collectAsState()
    val blocked = LocalMediaOverlayBlocking.current
    val currentKeys by rememberUpdatedState(keys)
    val enabled = viewed == null && !blocked && lifecycle.isAtLeast(Lifecycle.State.RESUMED)
    val visible by
        remember(list) {
            derivedStateOf {
                list.layoutInfo.let { layout ->
                    layout.visibleItemsInfo
                        .filter {
                            it.offset < layout.viewportEndOffset &&
                                it.offset + it.size > layout.viewportStartOffset
                        }
                        .mapNotNull { it.key as? String }
                        .toSet()
                }
            }
        }
    LaunchedEffect(registry, list, enabled) {
        snapshotFlow { list.layoutInfo to currentKeys }
            .collect { (layout, order) ->
                registry.sync(
                    layout,
                    order,
                    layout.visibleItemsInfo
                        .filter {
                            it.offset < layout.viewportEndOffset &&
                                it.offset + it.size > layout.viewportStartOffset
                        }
                        .mapNotNull { it.key as? String }
                        .toSet(),
                    enabled,
                )
            }
    }
    DisposableEffect(registry) { onDispose { registry.close() } }
    CompositionLocalProvider(
        LocalMediaViewer provides
            { media ->
                active = if (media.playback != null) media.id else null
                viewed = media
            },
        LocalViewedMedia provides viewed,
        LocalInlinePlayer provides active,
        LocalPlaybackBookmarks provides bookmarks,
        LocalMediaVisibilityRegistry provides registry,
        LocalMediaViewport provides bounds,
    ) {
        Box(Modifier.fillMaxSize().onGloballyPositioned { bounds = it.boundsInWindow() }) {
            content(active, { active = it }, if (enabled) visible else emptySet())
        }
        viewed?.let { media -> MediaViewer(media) { viewed = null } }
    }
}

/** One standalone message (a pin, a search hit) as a card; a press opens it in place. */
@Composable
internal fun MessageResultCard(
    message: MessageItem,
    channelName: String,
    pinned: Boolean,
    active: String?,
    onPlayer: (String?) -> Unit,
    onOpen: () -> Unit,
    onActions: () -> Unit,
    tag: String,
) {
    val external = message.external
    val author = message.authorName()
    val date =
        remember(message.atMillis, AppLanguage.locale) {
            SimpleDateFormat("dd MMM yyyy · HH:mm", AppLanguage.locale)
                .format(Date(message.atMillis))
        }
    Column(
        Modifier.fillMaxWidth()
            .padding(horizontal = 4.dp, vertical = 6.dp)
            .testTag(tag)
            .clip(RoundedCornerShape(18.dp))
            .background(MaterialTheme.colorScheme.surfaceContainerLow)
            .combinedClickable(
                onClick = onOpen,
                onClickLabel = ui(R.string.go_to_original_message),
                onLongClick = onActions,
                onLongClickLabel = ui(R.string.message_actions),
            )
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) {
                if (
                    external != null ||
                        message.avatar is com.papo.sdk.generated.FfiAvatarOwner.Webhook
                )
                    WebhookAvatar(message, Modifier.size(40.dp))
                else UserAvatar(message.authorId, author, Modifier.size(40.dp))
            }
            Row(
                Modifier.weight(1f).heightIn(min = 48.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    author,
                    color =
                        if (external == null) userNameColor(message.authorId)
                        else MaterialTheme.colorScheme.onSurface,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.weight(1f, false),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                if (external != null) AppBadge()
                if (pinned)
                    Icon(
                        Icons.Outlined.PushPin,
                        ui(R.string.pinned_message),
                        Modifier.size(14.dp),
                        tint = MaterialTheme.colorScheme.primary,
                    )
            }
            Text(
                date,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 2,
                modifier = Modifier.widthIn(max = 100.dp),
            )
        }
        if (channelName.isNotBlank())
            Text(
                "#$channelName",
                modifier = Modifier.padding(start = 58.dp),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.primary,
            )
        MessageContent(message, onActions) {
            MessageMedia(message, active, onPlayer, onActions)
        }
    }
}

/**
 * A standalone message's actions: Copy text, its links, Pin or Unpin and Delete, each only when the
 * SDK allows it, as in the conversation's sheet.
 */
@Composable
internal fun ResultMessageActions(
    scope: AccountScope,
    channelId: String,
    message: MessageItem,
    pinned: Boolean?,
    onDismiss: () -> Unit,
) {
    var deleting by remember(message.id) { mutableStateOf<FfiDeleteAs?>(null) }
    deleting?.let { by ->
        DeleteMessageDialog(scope, channelId, message, by, onDismiss = onDismiss)
        return
    }
    val clipboard = LocalClipboardManager.current
    val presentation by
        produceState<FfiMessagePresentation?>(null, message.message, pinned) {
            val source = message.message
            value = source?.let {
                runCatching { scope.session.messagePresentation(it, pinned) }.getOrNull()
            }
        }
    val actions = presentation?.actions
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.navigationBarsPadding()
                .heightIn(max = 640.dp)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp)
        ) {
            Text(
                message.authorName(),
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.padding(16.dp),
            )
            if (message.source.isNotBlank())
                SheetAction(ui(R.string.copy_text), Icons.Outlined.ContentCopy) {
                    clipboard.setText(AnnotatedString(message.source))
                    onDismiss()
                }
            MessageLinks(message)
            when (val pin = actions?.pin) {
                FfiPinChange.PIN,
                FfiPinChange.UNPIN -> PinAction(scope, channelId, message.id, pin, onDismiss)
                else -> {}
            }
            val deleteAs = actions?.delete
            if (deleteAs != null && deleteAs != FfiDeleteAs.UNSUPPORTED)
                SheetAction(ui(R.string.delete_message), Icons.Outlined.DeleteOutline) {
                    deleting = deleteAs
                }
            Spacer(Modifier.height(16.dp))
        }
    }
}

/** The conversation's pinned messages, newest pin first as the SDK lists them. */
@Composable
internal fun PinnedMessages(
    scope: AccountScope,
    channelId: String,
    channelName: String,
    pins: ConversationPins,
    onDismiss: () -> Unit,
    onOpen: (String) -> Unit,
) {
    var selected by remember { mutableStateOf<String?>(null) }
    val items = remember(pins.messages) { pins.messages.mapNotNull { scope.standaloneItem(it) } }
    val waiting = !pins.known && !pins.failed
    val list =
        rememberLazyListState(
            cacheWindow =
                remember { LazyLayoutCacheWindow(aheadFraction = 2f, behindFraction = 2f) }
        )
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
                        channelName,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                if (waiting) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                IconButton(onClick = onDismiss) {
                    Icon(Icons.Outlined.Close, ui(R.string.close_pinned_messages))
                }
            }
            if (pins.failed)
                Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        ui(R.string.couldn_t_load_pins_try_again),
                        Modifier.weight(1f),
                        color = MaterialTheme.colorScheme.error,
                    )
                    TextButton(onClick = pins::retry) { Text(ui(R.string.retry)) }
                }
            if (scope.connection != null && scope.connection !is FfiConnectionState.Online)
                Text(
                    ui(R.string.offline_showing_saved_pins),
                    Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            if (pins.known && items.isEmpty())
                EmptyState(ui(R.string.no_pinned_messages_yet), ui(R.string.pins_empty_description))
            Box(Modifier.weight(1f)) {
                MessageResultsMediaHost(list, items.map { "pin/${it.id}" }, channelId) {
                    active,
                    onPlayer,
                    visible ->
                    LazyColumn(
                        state = list,
                        modifier = Modifier.fillMaxSize().testTag("pinned-message-list"),
                        contentPadding = PaddingValues(8.dp),
                    ) {
                        items(items, key = { "pin/${it.id}" }) { message ->
                            CompositionLocalProvider(
                                LocalMediaRowId provides "pin/${message.id}",
                                LocalTimelineMediaVisible provides ("pin/${message.id}" in visible),
                            ) {
                                MessageResultCard(
                                    message,
                                    "",
                                    pinned = true,
                                    active,
                                    onPlayer,
                                    onOpen = {
                                        onDismiss()
                                        onOpen(message.id)
                                    },
                                    onActions = { selected = message.id },
                                    tag = "pin-${message.id}",
                                )
                            }
                        }
                    }
                    selected?.let { id ->
                        val message = items.firstOrNull { it.id == id }
                        if (message == null) selected = null
                        else
                            ResultMessageActions(scope, channelId, message, pins.pinned(id)) {
                                selected = null
                            }
                    }
                }
            }
        }
    }
}
