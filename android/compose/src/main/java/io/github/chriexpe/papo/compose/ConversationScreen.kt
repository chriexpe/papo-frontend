@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.ExperimentalFoundationApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.papo.sdk.generated.FfiHistoryClosedReason
import com.papo.sdk.generated.FfiReadingPosition
import com.papo.sdk.generated.FfiTimelineDirection
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineOpen
import com.papo.sdk.generated.displayName
import dev.chrisbanes.haze.hazeSource
import java.util.Date
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

/**
 * One open conversation: its SDK timeline window, reading overlay and composer, with the
 * established layout (floating header, read markers, shortcut pills, composer). A jump, a return to
 * the latest messages or a catch-up opens a new window; the old one is released.
 */
@Composable
internal fun ConversationScreen(
    scope: AccountScope,
    channelId: String,
    onBack: () -> Unit,
    onRevealingChannels: (Boolean) -> Unit = {},
) {
    val channelRow = scope.channels.rows.items.firstOrNull { it.id == channelId }
    val directRow = scope.directs.rows.items.firstOrNull { it.channelId == channelId }
    val direct = directRow != null
    val channelName =
        channelRow?.name ?: directRow?.let { displayName(it.nickname, it.username) } ?: ""
    val channelTopic = channelRow?.topic.orEmpty()
    val draftKey = "${scope.account.serverId}/${scope.account.userId}/$channelId"
    val appearance = LocalClientPreferences.current
    val composer = rememberConversationComposer(scope, channelId)
    // Names in rows come from the member list; start it with the conversation.
    scope.members
    val composerDraft = composer.draft
    val composerFocus = remember { androidx.compose.ui.focus.FocusRequester() }

    // The window: what to open and how many times a new one was asked for.
    val savedPosition =
        remember(draftKey) {
            if (appearance.openNewest) null
            else runCatching { scope.session.readingPosition(channelId) }.getOrNull()
        }
    var opening by
        remember(draftKey) {
            mutableStateOf<FfiTimelineOpen>(
                savedPosition?.let { FfiTimelineOpen.LiveAt(it.messageId) } ?: FfiTimelineOpen.Live
            )
        }
    var seek by
        remember(draftKey) {
            mutableStateOf<(suspend () -> com.papo.sdk.generated.FfiTimeline)?>(null)
        }
    var request by remember(draftKey) { mutableIntStateOf(0) }
    val windowOpening = rememberConversationWindow(scope, channelId, opening, request, seek)
    val window = (windowOpening as? WindowOpening.Open)?.window
    val shown = windowOpening as? WindowOpening.Open
    // A newer request is still opening while the previous window stays shown.
    val openingNewer = windowOpening.request != request && shown?.failedRequest != request
    val closedReason = window?.closed ?: (windowOpening as? WindowOpening.Refused)?.reason
    val refused = windowOpening is WindowOpening.Refused || window?.closed != null
    // A channel that was deleted or removed leaves the conversation, as before.
    LaunchedEffect(closedReason) {
        if (
            closedReason == FfiHistoryClosedReason.CHANNEL_DELETED ||
                closedReason == FfiHistoryClosedReason.CHANNEL_REMOVED ||
                closedReason == FfiHistoryClosedReason.NOT_FOUND
        )
            onBack()
    }
    val rows = window?.rows?.rows?.items.orEmpty()
    val live = shown?.live == true
    val reading = window?.reading
    val catchUp = reading?.catchUp
    val arrivals = reading?.arrivals?.count?.toInt() ?: 0
    val seeking = catchUp?.seeking == true

    val dimensions = LocalUiDimensions.current
    var descriptionExpanded by
        rememberSaveable(draftKey) {
            mutableStateOf(appearance.showDescription && channelTopic.isNotBlank())
        }
    var descriptionTouched by remember(draftKey) { mutableStateOf(false) }
    LaunchedEffect(draftKey) {
        if (descriptionExpanded) {
            delay(6000)
            if (!descriptionTouched) descriptionExpanded = false
        }
    }
    var composerFocused by remember(draftKey) { mutableStateOf(false) }
    val listState =
        rememberLazyListState(
            cacheWindow =
                remember { LazyLayoutCacheWindow(aheadFraction = 2f, behindFraction = 2f) }
        )
    val playbackBookmarks = remember(draftKey) { PlaybackBookmarks() }
    var activeMedia by remember(draftKey) { mutableStateOf<String?>(null) }
    var viewedMedia by remember(draftKey) { mutableStateOf<ViewerMedia?>(null) }
    val mediaVisibility = remember(draftKey) { MediaVisibilityRegistry() }
    DisposableEffect(mediaVisibility) { onDispose { mediaVisibility.close() } }
    var listBounds by remember { mutableStateOf(Rect.Zero) }
    val coroutines = rememberCoroutineScope()

    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val overlayBlocking by rememberUpdatedState(LocalMediaOverlayBlocking.current)
    val density = LocalDensity.current
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    // Check the platform at dispatch time: Compose's IME insets can lag (or stay zero) after a
    // dialog on newer Android versions.
    val nativeView = androidx.compose.ui.platform.LocalView.current
    val imeInsets = WindowInsets.ime
    androidx.activity.compose.BackHandler(!overlayBlocking) {
        val keyboardVisible =
            androidx.core.view.ViewCompat.getRootWindowInsets(nativeView)
                ?.isVisible(androidx.core.view.WindowInsetsCompat.Type.ime()) == true
        if (keyboardVisible || imeInsets.getBottom(density) > 0) {
            keyboard?.hide()
            focus.clearFocus()
        } else onBack()
    }
    var headerHeight by remember { mutableStateOf(90.dp) }
    var composerHeight by remember { mutableStateOf(90.dp) }
    var highlighted by remember(draftKey) { mutableStateOf<String?>(null) }
    var viewportPhase by
        remember(draftKey) { mutableStateOf<ViewportPhase>(ViewportPhase.Restoring) }
    fun dispatchViewport(event: ViewportEvent) {
        viewportPhase = reduceViewport(viewportPhase, event)
    }
    val positionReady = viewportPhase !is ViewportPhase.Restoring
    val nearBottom by remember {
        derivedStateOf {
            listState.firstVisibleItemIndex == 0 && listState.firstVisibleItemScrollOffset == 0
        }
    }
    var latestPhase by remember(draftKey) { mutableStateOf(LatestPhase.FirstNew) }
    val groupingEnabled = LocalMessageAppearance.current.grouped
    // Sheets and pickers that cover the list join this gate as their groups move.
    val readingBlocked = overlayBlocking || viewedMedia != null
    val currentBlocked by rememberUpdatedState(readingBlocked)

    // Rows newest first for the reversed list, without copying the SDK list: index from its end.
    fun rowAt(index: Int): FfiTimelineItem = rows[rows.size - 1 - index]
    val target: String? =
        (viewportPhase as? ViewportPhase.Navigating)?.target
            ?: (opening as? FfiTimelineOpen.LiveAt)?.messageId?.takeIf { !positionReady }

    fun open(
        next: FfiTimelineOpen,
        from: (suspend () -> com.papo.sdk.generated.FfiTimeline)? = null,
    ) {
        opening = next
        seek = from
        request++
    }
    fun jumpToMessage(id: String) {
        if (id.isBlank()) return
        focus.clearFocus()
        keyboard?.hide()
        // A message already in this window is scrolled to; any other opens a window around it.
        if (rows.none { it.messageId() == id }) open(FfiTimelineOpen.FocusedAt(id))
        dispatchViewport(ViewportEvent.JumpRequested(request.toULong(), id))
    }
    fun openOriginal(id: String) {
        latestPhase = LatestPhase.FirstNew
        jumpToMessage(id)
    }
    fun jumpToLatest(armClear: Boolean = false) {
        highlighted = null
        latestPhase = if (armClear) LatestPhase.ClearCatchUp else LatestPhase.FirstNew
        dispatchViewport(ViewportEvent.LatestRequested)
        if (!live) open(FfiTimelineOpen.Live)
    }
    fun latestMessages() {
        if (
            appearance.catchUpHourglass &&
                nearBottom &&
                live &&
                latestPhase == LatestPhase.ClearCatchUp &&
                catchUp != null
        ) {
            window?.let { coroutines.launch { it.clearCatchUp() } }
            latestPhase = LatestPhase.FirstNew
        } else if (arrivals > 0 && latestPhase == LatestPhase.FirstNew) {
            val first = reading?.arrivals?.oldestUnseen?.id
            latestPhase = LatestPhase.Latest
            if (first != null) jumpToMessage(first) else jumpToLatest()
        } else jumpToLatest(armClear = true)
    }

    // Positioning: once the window's rows hold the target (or, live, any row), place it.
    LaunchedEffect(window, rows.size, viewportPhase) {
        window ?: return@LaunchedEffect
        when (val phase = viewportPhase) {
            ViewportPhase.Restoring -> {
                val anchor = target
                if (anchor != null) {
                    val index = (0 until rows.size).firstOrNull { rowAt(it).messageId() == anchor }
                    if (index == null) {
                        if (rows.isNotEmpty() && windowOpening is WindowOpening.Open)
                            listState.scrollToItem(0)
                        else return@LaunchedEffect
                    } else listState.scrollToItem(index, savedPosition?.offsetUnits?.toInt() ?: 0)
                } else listState.scrollToItem(0)
                withFrameNanos {}
                dispatchViewport(ViewportEvent.Restored(nearBottom && live))
            }
            is ViewportPhase.Navigating -> {
                val index =
                    (0 until rows.size).firstOrNull { rowAt(it).messageId() == phase.target }
                        ?: return@LaunchedEffect
                val layout = listState.layoutInfo
                val available =
                    (layout.viewportSize.height -
                            layout.beforeContentPadding -
                            layout.afterContentPadding)
                        .coerceAtLeast(1)
                val item = layout.visibleItemsInfo.firstOrNull { it.index == index }
                if (item == null) listState.animateScrollToItem(index, -available / 3)
                else if (item.size <= available) {
                    val distance =
                        when {
                            item.offset < 0 -> item.offset
                            item.offset + item.size > available ->
                                item.offset + item.size - available
                            else -> 0
                        }
                    if (distance != 0) listState.animateScrollBy(distance.toFloat())
                }
                dispatchViewport(ViewportEvent.Positioned(phase.serial))
                highlighted = phase.target
            }
            ViewportPhase.ReturningToLatest ->
                if (live && rows.isNotEmpty()) {
                    withFrameNanos {}
                    try {
                        listState.animateScrollToItem(0)
                    } finally {
                        dispatchViewport(ViewportEvent.Settled)
                    }
                }
            is ViewportPhase.Free -> {}
        }
    }
    LaunchedEffect(windowOpening) {
        val navigating = viewportPhase as? ViewportPhase.Navigating
        // A jump the SDK refused, or that opened somewhere else (the message is gone), ends; the
        // shown window stays.
        if (
            navigating != null &&
                shown != null &&
                (shown.failedRequest == request ||
                    (shown.request == request &&
                        shown.anchor != navigating.target &&
                        rows.none { it.messageId() == navigating.target }))
        )
            dispatchViewport(
                ViewportEvent.Terminal(navigating.serial, NavigationResult.Unavailable)
            )
        if (windowOpening is WindowOpening.Refused) {
            (viewportPhase as? ViewportPhase.Navigating)?.let {
                dispatchViewport(ViewportEvent.Terminal(it.serial, NavigationResult.Failed))
            }
            if (viewportPhase is ViewportPhase.Restoring)
                dispatchViewport(ViewportEvent.Restored(following = false))
        }
    }
    LaunchedEffect(draftKey, highlighted) {
        val shown = highlighted ?: return@LaunchedEffect
        delay(1800)
        if (highlighted == shown) highlighted = null
    }
    // New messages at the live head follow the reader who is already there.
    LaunchedEffect(draftKey, rows.lastOrNull()) {
        val free = viewportPhase as? ViewportPhase.Free ?: return@LaunchedEffect
        if (free.following && live) {
            dispatchViewport(ViewportEvent.AutoScrollStarted)
            try {
                listState.animateScrollToItem(0)
            } finally {
                dispatchViewport(ViewportEvent.AutoScrollFinished)
            }
        }
    }
    LaunchedEffect(draftKey, nearBottom, listState.isScrollInProgress) {
        val free = viewportPhase as? ViewportPhase.Free
        if (free != null) {
            dispatchViewport(
                ViewportEvent.NearBottomChanged(nearBottom && !listState.isScrollInProgress)
            )
            if (
                !free.autoScrolling &&
                    listState.isScrollInProgress &&
                    latestPhase == LatestPhase.ClearCatchUp
            )
                latestPhase = LatestPhase.FirstNew
        }
    }
    HistoryPrefetch(
        listState,
        "$draftKey/$request",
        ready = window != null && positionReady && !seeking,
        canLoadOlder = window?.olderExhausted == false,
        canLoadNewer = window?.newerExhausted == false && !live,
        loading = window?.loadingOlder == true || window?.loadingNewer == true,
        loadOlder = {
            window?.let { coroutines.launch { it.paginate(FfiTimelineDirection.OLDER) } }
        },
        loadNewer = {
            window?.let { coroutines.launch { it.paginate(FfiTimelineDirection.NEWER) } }
        },
    )

    // Reading: report only rows the person could actually see, with the stamp they were shown in,
    // while the screen is resumed and nothing covers it.
    LaunchedEffect(window) {
        val current = window ?: return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            var continuous = false
            snapshotFlow {
                val layout = listState.layoutInfo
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
                val allowed = viewportCanReport(viewportPhase) && !currentBlocked && !seeking
                val anchor =
                    if (!listState.isScrollInProgress)
                        layout.visibleItemsInfo
                            .firstOrNull { (it.key as? String) in exposed }
                            ?.let { it.key as String to -it.offset }
                    else null
                Triple(exposed, allowed, anchor)
            }
                .distinctUntilChanged()
                .collect { (ids, allowed, anchor) ->
                    if (!allowed) {
                        continuous = false
                        return@collect
                    }
                    current.reportVisible(ids, continuous)
                    continuous = true
                    if (nearBottom) {
                        dispatchViewport(ViewportEvent.NearBottomChanged(true))
                        if (latestPhase == LatestPhase.Latest) latestPhase = LatestPhase.FirstNew
                    }
                    anchor?.let { (id, offset) ->
                        runCatching {
                            scope.session.saveReadingPosition(
                                channelId,
                                FfiReadingPosition(id, offset.toLong()),
                            )
                        }
                    }
                }
        }
    }

    val interactions =
        remember(draftKey) {
            TimelineInteractions(mutableStateOf<(TimelineInteraction) -> Unit>({}))
        }
    val currentInteraction =
        rememberUpdatedState<(TimelineInteraction) -> Unit> { action ->
            when (action) {
                is TimelineInteraction.Reply -> {
                    composer.replyTo(action.id)
                    coroutines.launch {
                        withFrameNanos {}
                        composerFocus.requestFocus()
                        keyboard?.show()
                    }
                }
                is TimelineInteraction.Mention -> {
                    val name = scope.memberName(action.userId) ?: return@rememberUpdatedState
                    composer.update(composerDraft.mention(action.userId, name))
                    composerFocus.requestFocus()
                    keyboard?.show()
                }
                is TimelineInteraction.Jump -> openOriginal(action.id)
                is TimelineInteraction.Player -> activeMedia = action.id
                // Reactions, reactor lists and media players move with their groups.
                else -> {}
            }
        }
    val routed = remember(draftKey) { TimelineInteractions(currentInteraction) }

    CompositionLocalProvider(
        LocalMediaViewer provides
            { media ->
                activeMedia = if (media.playback != null) media.id else null
                viewedMedia = media
            },
        LocalViewedMedia provides viewedMedia,
        LocalInlinePlayer provides activeMedia,
        LocalPlaybackBookmarks provides playbackBookmarks,
        LocalMediaVisibilityRegistry provides mediaVisibility,
    ) {
        Box(
            Modifier.fillMaxSize()
                .conversationSwipeBack(
                    enabled = !overlayBlocking,
                    onBack = onBack,
                    onRevealing = onRevealingChannels,
                )
                .background(MaterialTheme.colorScheme.background)
                .imePadding()
                .navigationBarsPadding()
        ) {
            LazyColumn(
                state = listState,
                reverseLayout = true,
                modifier =
                    Modifier.fillMaxSize()
                        .hazeSource(LocalHaze.current)
                        .testTag("message-list")
                        .onGloballyPositioned { listBounds = it.boundsInWindow() },
                contentPadding =
                    PaddingValues(top = headerHeight + 8.dp, bottom = composerHeight + 8.dp),
            ) {
                if (refused)
                    item("empty") {
                        EmptyState(ui(R.string.couldn_t_open_conversation), "")
                    }
                else if (window != null && rows.none { it.messageId() != null })
                    item("empty") {
                        val online =
                            scope.connection is com.papo.sdk.generated.FfiConnectionState.Online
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
                            val grouped =
                                groupingEnabled && older != null && continues(older, message)
                            TimelineMessage(
                                message,
                                grouped = grouped,
                                afterMedia = grouped && older?.hasMedia == true,
                                canReply = !overlayBlocking && viewedMedia == null,
                                highlighted = highlighted == message.id,
                                joinPrevious =
                                    message.highlightKind.isNotBlank() &&
                                        older?.highlightKind == message.highlightKind,
                                joinNext =
                                    message.highlightKind.isNotBlank() &&
                                        newer?.highlightKind == message.highlightKind,
                                viewport = listBounds,
                                mediaVisible = !overlayBlocking && viewedMedia == null,
                                activePlayer = activeMedia,
                                interactions = routed,
                                showCompactTime = !grouped,
                            )
                        }
                        is FfiTimelineItem.Date ->
                            ConversationDateHeader(java.time.LocalDate.ofEpochDay(row.day))
                        is FfiTimelineItem.Gap ->
                            HistoryGapRow(row.gap.direction == FfiTimelineDirection.NEWER) {
                                window?.fillGap(row.gap) ?: false
                            }
                        is FfiTimelineItem.Loading ->
                            Box(
                                Modifier.fillMaxWidth().padding(12.dp),
                                contentAlignment = Alignment.Center,
                            ) {
                                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                            }
                        // The unread boundary is drawn by the read-marker overlay below.
                        else -> Spacer(Modifier.height(0.dp))
                    }
                }
            }

            ConversationReadMarkers(
                listState,
                unreadStart =
                    rows.firstNotNullOfOrNull { (it as? FfiTimelineItem.Unread)?.beforeMessageId },
                gapStart = catchUp?.startTargetId,
                gapEnd = catchUp?.endBeforeId,
                appearance.catchUpHourglass,
                headerHeight + 8.dp,
                composerHeight + 8.dp,
                appearance.avatars && !LocalMessageAppearance.current.extraCompact,
            )

            // Content can continue behind glass, while system status symbols keep a quiet,
            // legible background even when a message scrolls under them.
            Box(
                Modifier.align(Alignment.TopCenter)
                    .fillMaxWidth()
                    .height(WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 20.dp)
                    .background(
                        Brush.verticalGradient(
                            listOf(
                                MaterialTheme.colorScheme.background,
                                MaterialTheme.colorScheme.background,
                                Color.Transparent,
                            )
                        )
                    )
            )
            Column(
                Modifier.align(Alignment.TopCenter)
                    .statusBarsPadding()
                    .padding(horizontal = dimensions.floatingPadding, vertical = 8.dp)
                    .onSizeChanged {
                        val measuredHeight = with(density) { it.height.toDp() }
                        headerHeight = measuredHeight + dimensions.floatingPadding * 2 + 8.dp
                    }
            ) {
                GlassPill(Modifier.fillMaxWidth()) {
                    Column(
                        Modifier.fillMaxWidth()
                            .testTag("channel-header")
                            .animateContentSize()
                            .clickable(
                                role = Role.Button,
                                onClickLabel =
                                    if (descriptionExpanded) ui(R.string.hide_channel_description)
                                    else ui(R.string.show_channel_description),
                            ) {
                                descriptionTouched = true
                                descriptionExpanded = !descriptionExpanded
                            }
                            .semantics {
                                stateDescription =
                                    if (descriptionExpanded) ui(R.string.expanded)
                                    else ui(R.string.collapsed)
                            }
                    ) {
                        Row(
                            Modifier.fillMaxWidth().padding(dimensions.surfaceInset),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Row(
                                Modifier.width(96.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                IconButton(onClick = onBack) {
                                    Icon(
                                        Icons.Outlined.ArrowBack,
                                        ui(R.string.back_to_conversations),
                                    )
                                }
                                UpdateIndicator()
                            }
                            Text(
                                channelName,
                                modifier = Modifier.weight(1f).padding(horizontal = 4.dp),
                                textAlign = TextAlign.Center,
                                style = MaterialTheme.typography.titleMedium,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            // Pins and the member list move with their groups.
                            IconButton(onClick = {}) {
                                Icon(Icons.Outlined.PushPin, ui(R.string.pinned_messages))
                            }
                            IconButton(onClick = {}) {
                                Icon(
                                    Icons.Outlined.PeopleOutline,
                                    ui(R.string.community_members),
                                )
                            }
                        }
                        if (descriptionExpanded) {
                            Text(
                                channelTopic.ifBlank {
                                    if (direct)
                                        ui(R.string.direct_conversation_with_1_s, channelName)
                                    else ui(R.string.no_channel_description_yet)
                                },
                                modifier =
                                    Modifier.fillMaxWidth()
                                        .padding(horizontal = 20.dp)
                                        .padding(top = 2.dp, bottom = 18.dp)
                                        .heightIn(max = 160.dp)
                                        .verticalScroll(rememberScrollState()),
                                textAlign = TextAlign.Center,
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                val connection = scope.connection
                if (
                    connection != null &&
                        connection !is com.papo.sdk.generated.FfiConnectionState.Online
                )
                    GlassPill(Modifier.padding(top = 8.dp), radius = 24) {
                        ConnectionBanner(
                            if (connection is com.papo.sdk.generated.FfiConnectionState.Offline)
                                "offline"
                            else "connecting"
                        ) {
                            runCatching { scope.session.reconnect() }
                        }
                    }
            }

            Column(
                Modifier.align(Alignment.BottomEnd)
                    .padding(
                        end = dimensions.composerPadding + dimensions.surfaceInset,
                        bottom = composerHeight + 8.dp,
                    ),
                verticalArrangement = Arrangement.spacedBy(8.dp),
                horizontalAlignment = Alignment.End,
            ) {
                if (appearance.catchUpHourglass && catchUp != null && window != null)
                    GlassPill(radius = 18) {
                        IconButton(
                            onClick = {
                                latestPhase = LatestPhase.FirstNew
                                focus.clearFocus()
                                keyboard?.hide()
                                val from = window
                                open(FfiTimelineOpen.Live) { from.seekCatchUp() }
                            },
                            modifier = Modifier.size(48.dp).testTag("hourglass-shortcut"),
                        ) {
                            Icon(
                                Icons.Outlined.HourglassEmpty,
                                ui(R.string.go_to_oldest_unread_message_in_catch_up_block),
                            )
                        }
                    }
                if (
                    (!nearBottom || !live || appearance.catchUpHourglass && catchUp != null) &&
                        rows.isNotEmpty()
                )
                    BadgedBox(
                        badge = {
                            if (arrivals > 0)
                                Badge(Modifier.testTag("latest-count")) {
                                    Text(shortcutCount(arrivals))
                                }
                        }
                    ) {
                        GlassPill(Modifier.testTag("latest-messages"), radius = 18) {
                            IconButton(
                                onClick = ::latestMessages,
                                modifier = Modifier.size(48.dp),
                            ) {
                                Icon(
                                    Icons.Outlined.ArrowDownward,
                                    if (
                                        appearance.catchUpHourglass &&
                                            nearBottom &&
                                            latestPhase == LatestPhase.ClearCatchUp &&
                                            catchUp != null
                                    )
                                        ui(R.string.clear_catch_up_block)
                                    else if (arrivals > 0 && latestPhase == LatestPhase.FirstNew)
                                        ui(R.string.go_to_first_new_message)
                                    else ui(R.string.latest_messages),
                                )
                            }
                        }
                    }
            }
            Column(
                Modifier.align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .onSizeChanged { composerHeight = with(density) { it.height.toDp() } }
                    .testTag("chat-composer")
                    .padding(dimensions.composerPadding)
            ) {
                if (openingNewer || seeking)
                    GlassPill(Modifier.fillMaxWidth().padding(bottom = 8.dp), radius = 24) {
                        Row(
                            Modifier.padding(start = 16.dp, end = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                            Text(
                                if (seeking) ui(R.string.loading_earlier_unread_messages)
                                else ui(R.string.opening_original_message),
                                style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.weight(1f),
                            )
                            TextButton(onClick = { jumpToLatest() }) { Text(ui(R.string.cancel)) }
                        }
                    }
                if (composerFocused)
                    ComposerSuggestions(composerDraft, scope, channelId) { composer.update(it) }
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(dimensions.composerGap),
                    verticalAlignment = Alignment.Bottom,
                ) {
                    Column(Modifier.weight(1f)) {
                        TypingIndicator(scope.typingNames(channelId), "")
                        GlassPill(radius = 28) {
                            Column {
                                val reply = composer.reply
                                if (reply != null)
                                    Row(
                                        Modifier.testTag("composer-reply")
                                            .clickable(
                                                role = Role.Button,
                                                onClickLabel = ui(R.string.open_original_message),
                                            ) {
                                                openOriginal(reply)
                                            }
                                            .padding(start = 18.dp, top = 8.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Icon(
                                            Icons.Outlined.Reply,
                                            null,
                                            Modifier.size(18.dp),
                                            tint = MaterialTheme.colorScheme.primary,
                                        )
                                        val original =
                                            remember(rows.size, reply) {
                                                rows.firstNotNullOfOrNull { row ->
                                                    (row as? FfiTimelineItem.Message)
                                                        ?.takeIf { it.id == reply }
                                                        ?.let { scope.replyLine(it) }
                                                }
                                            }
                                        Text(
                                            original ?: ui(R.string.reply_to_message),
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            style = MaterialTheme.typography.labelMedium,
                                            modifier = Modifier.weight(1f).padding(start = 8.dp),
                                        )
                                        IconButton(onClick = { composer.replyTo(null) }) {
                                            Icon(
                                                Icons.Outlined.Close,
                                                ui(R.string.cancel_reply),
                                                Modifier.size(18.dp),
                                            )
                                        }
                                    }
                                AdaptiveComposer(
                                    draft = composerDraft,
                                    editor = { inputModifier, markdown ->
                                        ComposerInput(
                                            composerDraft,
                                            scope,
                                            ui(
                                                R.string.message_to,
                                                if (direct) channelName else "#$channelName",
                                            ),
                                            onChange = composer::update,
                                            modifier = inputModifier.focusRequester(composerFocus),
                                            markdown = markdown,
                                            onSubmit =
                                                if (appearance.enterToSend)
                                                    ({ composer.send { jumpToLatest() } })
                                                else null,
                                            onFocusChange = { composerFocused = it },
                                            animationsAllowed = appearance.animations,
                                            // As before: only where everyone can be
                                            // mentioned, never in a direct conversation.
                                            highlightEveryone = !direct && scope.everyoneMessage,
                                        )
                                    },
                                    actions = {
                                        // The emoji and GIF pickers move with the expressions
                                        // group.
                                        IconButton(onClick = {}, modifier = Modifier.size(48.dp)) {
                                            Icon(
                                                Icons.Outlined.SentimentSatisfiedAlt,
                                                ui(R.string.emoji_and_stickers),
                                                Modifier.size(22.dp),
                                            )
                                        }
                                        IconButton(
                                            onClick = {},
                                            modifier = Modifier.size(48.dp),
                                        ) {
                                            Icon(
                                                Icons.Outlined.GifBox,
                                                ui(R.string.gif_picker),
                                                Modifier.size(24.dp),
                                            )
                                        }
                                        ComposerSendButton(
                                            canSend = composerDraft.text.isNotBlank(),
                                            enabled = composer.unsettled == 0,
                                            busy = composer.unsettled > 0,
                                            onEmbeds = {},
                                            onSend = { composer.send { jumpToLatest() } },
                                        )
                                    },
                                )
                                if (composer.problem.isNotBlank())
                                    Text(
                                        composer.problem,
                                        color = MaterialTheme.colorScheme.error,
                                        style = MaterialTheme.typography.labelSmall,
                                        modifier = Modifier.padding(start = 18.dp, bottom = 8.dp),
                                    )
                            }
                        }
                    }
                }
            }
        }
    }
    viewedMedia?.let { media ->
        CompositionLocalProvider(LocalPlaybackBookmarks provides playbackBookmarks) {
            MediaViewer(media) { viewedMedia = null }
        }
    }
}

/** The step back to "following" after a jump: first unread arrival, then the latest. */
internal enum class LatestPhase {
    FirstNew,
    Latest,
    ClearCatchUp,
}

@Composable
internal fun SheetAction(
    label: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    onClick: () -> Unit,
) {
    ListItem(
        headlineContent = { Text(label) },
        leadingContent = { Icon(icon, null) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.clickable(onClick = onClick),
    )
}

private fun shortcutCount(count: Int) = if (count > 99) "99+" else count.toString()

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

private fun rowType(row: FfiTimelineItem): String =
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
private fun messageNeighbour(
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

/** The reply strip's "Reply to name: text" line for a message in this window. */
private fun AccountScope.replyLine(row: FfiTimelineItem.Message): String {
    val item = messageItem(row)
    val author =
        if (item.personAuthor) memberName(item.authorId) ?: ui(R.string.someone) else item.author
    return ui(R.string.reply_to_1_s_2_s, author, snippetText(row.message.snippet(row.content)))
}
