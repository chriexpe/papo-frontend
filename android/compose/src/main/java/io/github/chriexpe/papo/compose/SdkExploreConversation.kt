package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.generated.FfiLocalSampleItem
import dev.chrisbanes.haze.hazeSource
import java.time.LocalDate
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Sample layout/decoder lifetimes only; no real timeline or reading reports are constructed. */
@Composable
internal fun SdkExploreConversation(
    channel: ExploreChannel,
    nowMs: Long,
    onBack: () -> Unit,
    onRevealing: (Boolean) -> Unit,
    onUnavailable: () -> Unit,
) =
    key(channel.id) {
        val result = remember(channel, nowMs) { runCatching { exploreRows(channel, nowMs) } }
        val rows = result.getOrNull().orEmpty()
        DisposableEffect(rows) { onDispose { closeExploreRows(rows) } }
        val displayed = remember(rows) { rows.asReversed() }
        val list = rememberLazyListState()
        val scope = rememberCoroutineScope()
        val density = LocalDensity.current
        val focus = LocalFocusManager.current
        val keyboard = LocalSoftwareKeyboardController.current
        val dimensions = LocalUiDimensions.current
        var headerHeight by remember { mutableStateOf(90.dp) }
        var composerHeight by remember { mutableStateOf(90.dp) }
        var viewport by remember { mutableStateOf<Rect?>(null) }
        var highlighted by remember { mutableStateOf<String?>(null) }
        var viewer by remember { mutableStateOf<ExploreMedia?>(null) }
        val inlinePlayer = remember { mutableStateOf<Any?>(null) }
        val media = remember { MediaVisibilityRegistry() }
        val bookmarks = remember { PlaybackBookmarks() }
        DisposableEffect(media) { onDispose { media.close() } }
        val leave = {
            keyboard?.hide()
            focus.clearFocus()
            onBack()
        }
        val lifecycle = LocalLifecycleOwner.current.lifecycle
        val lifecycleState by lifecycle.currentStateFlow.collectAsState()
        val enabled =
            lifecycleState.isAtLeast(Lifecycle.State.RESUMED) &&
                LocalWindowInfo.current.isWindowFocused &&
                viewer == null &&
                !LocalMediaOverlayBlocking.current
        val order =
            remember(displayed) { displayed.mapNotNull { (it as? FfiLocalSampleItem.Message)?.id } }
        LaunchedEffect(media, enabled, order) {
            snapshotFlow { list.layoutInfo }
                .collect { layout ->
                    media.sync(
                        layout,
                        order,
                        layout.visibleItemsInfo.mapNotNull { it.key as? String }.toSet(),
                        enabled,
                    )
                }
        }
        fun original(id: String) {
            val index = displayed.indexOfFirst { it is FfiLocalSampleItem.Message && it.id == id }
            if (index < 0) onUnavailable()
            else
                scope.launch {
                    highlighted = id
                    list.animateScrollToItem(index)
                    delay(1800)
                    if (highlighted == id) highlighted = null
                }
        }
        CompositionLocalProvider(
            LocalTimelineMediaVisible provides enabled,
            LocalMediaViewport provides viewport,
            LocalMediaVisibilityRegistry provides media,
            LocalPlaybackBookmarks provides bookmarks,
            LocalSdkInlinePlayer provides inlinePlayer,
        ) {
            Box(
                Modifier.fillMaxSize()
                    .conversationSwipeBack(viewer == null, leave, onRevealing)
                    .background(MaterialTheme.colorScheme.background)
                    .imePadding()
                    .navigationBarsPadding()
                    .testTag("explore-conversation")
            ) {
                LazyColumn(
                    Modifier.fillMaxSize()
                        .hazeSource(LocalHaze.current)
                        .onGloballyPositioned { viewport = it.boundsInWindow() }
                        .testTag("messages"),
                    state = list,
                    reverseLayout = true,
                    contentPadding =
                        PaddingValues(top = headerHeight + 8.dp, bottom = composerHeight + 8.dp),
                ) {
                    itemsIndexed(
                        displayed,
                        key = { index, item ->
                            when (item) {
                                is FfiLocalSampleItem.Message -> item.id
                                is FfiLocalSampleItem.Date -> "date/${item.beforeMessageId}"
                                FfiLocalSampleItem.Unsupported -> "unsupported/$index"
                            }
                        },
                    ) { index, item ->
                        when (item) {
                            is FfiLocalSampleItem.Date ->
                                ConversationDateHeader(LocalDate.ofEpochDay(item.day))
                            is FfiLocalSampleItem.Message ->
                                CompositionLocalProvider(LocalMediaRowId provides item.id) {
                                    SdkExploreMessage(
                                        item,
                                        displayed.getOrNull(index + 1)
                                            as? FfiLocalSampleItem.Message,
                                        highlighted == item.id,
                                        ::original,
                                        { viewer = it },
                                        onUnavailable,
                                    )
                                }
                            FfiLocalSampleItem.Unsupported ->
                                Text(ui(R.string.conversation_unavailable))
                        }
                    }
                }
                if (result.isFailure)
                    Text(
                        ui(R.string.conversation_unavailable),
                        Modifier.align(Alignment.Center),
                        color = MaterialTheme.colorScheme.error,
                    )
                NativeConversationHeader(
                    channel.id,
                    channel.name,
                    channel.topic,
                    channel.direct,
                    leave,
                    onUnavailable,
                    onUnavailable,
                    onHeight = { height, _ -> headerHeight = height },
                )
                Column(
                    Modifier.align(Alignment.BottomCenter)
                        .fillMaxWidth()
                        .onSizeChanged { composerHeight = with(density) { it.height.toDp() } }
                        .testTag("chat-composer")
                        .padding(dimensions.composerPadding)
                ) {
                    SdkExploreComposer(channel, onUnavailable)
                }
            }
        }
        viewer?.let { original ->
            ExploreMediaViewer(original) { if (viewer === original) viewer = null }
        }
    }
