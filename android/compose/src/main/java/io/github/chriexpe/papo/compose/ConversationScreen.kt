@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.ExperimentalFoundationApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.generated.FfiHistoryClosedReason
import com.papo.sdk.generated.FfiReactionEmoji
import com.papo.sdk.generated.FfiReadingPosition
import com.papo.sdk.generated.FfiTimelineDirection
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineOpen
import com.papo.sdk.generated.displayName
import kotlinx.coroutines.delay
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
    focusMessage: String? = null,
) {
    val channelRow = scope.channels.rows.items.firstOrNull { it.id == channelId }
    val directRow = scope.directs.rows.items.firstOrNull { it.channelId == channelId }
    val direct = directRow != null
    val channelName =
        channelRow?.name ?: directRow?.let { displayName(it.nickname, it.username) } ?: ""
    val channelTopic = channelRow?.topic.orEmpty()
    ReportVisibleConversation(scope, channelId)
    val draftKey = "${scope.account.serverId}/${scope.account.userId}/$channelId"
    val appearance = LocalClientPreferences.current
    val composer = rememberConversationComposer(scope, channelId)
    // Names in rows come from the member list; start it with the conversation.
    scope.members
    val composerDraft = composer.draft
    val composerFocus = remember { androidx.compose.ui.focus.FocusRequester() }
    val openProfile = LocalOpenProfile.current
    val serverName = scope.metadata?.server?.name.orEmpty()
    var emojiPicker by remember(draftKey) { mutableStateOf(false) }
    var pickerSearch by remember(draftKey) { mutableStateOf("") }
    var pickerSearchRequested by remember(draftKey) { mutableStateOf(false) }
    var pickerDetail by remember(draftKey) { mutableStateOf<String?>(null) }
    var reactingTo by remember(draftKey) { mutableStateOf<String?>(null) }
    var gifPicker by remember(draftKey) { mutableStateOf(false) }
    var showingMembers by remember(draftKey) { mutableStateOf(false) }
    fun closeEmojiPicker() {
        emojiPicker = false
        pickerSearchRequested = false
        pickerSearch = ""
    }

    // The window: what to open and how many times a new one was asked for.
    val savedPosition =
        remember(draftKey) {
            if (appearance.openNewest) null
            else runCatching { scope.session.readingPosition(channelId) }.getOrNull()
        }
    var opening by
        remember(draftKey) {
            mutableStateOf<FfiTimelineOpen>(
                focusMessage?.let { FfiTimelineOpen.FocusedAt(it) }
                    ?: savedPosition?.let { FfiTimelineOpen.LiveAt(it.messageId) }
                    ?: FfiTimelineOpen.Live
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
        } else if (emojiPicker) closeEmojiPicker() else onBack()
    }
    var headerHeight by remember { mutableStateOf(90.dp) }
    var composerHeight by remember { mutableStateOf(90.dp) }
    var highlighted by remember(draftKey) { mutableStateOf<String?>(null) }
    var viewportPhase by
        remember(draftKey) { mutableStateOf<ViewportPhase>(ViewportPhase.Restoring) }
    fun dispatchViewport(event: ViewportEvent) {
        viewportPhase = reduceViewport(viewportPhase, event)
    }
    // Opened at a message (a search hit): bring it into view and highlight it, as a jump does.
    LaunchedEffect(draftKey) {
        focusMessage?.let { dispatchViewport(ViewportEvent.JumpRequested(0uL, it)) }
    }
    val positionReady = viewportPhase !is ViewportPhase.Restoring
    val nearBottom by remember {
        derivedStateOf {
            listState.firstVisibleItemIndex == 0 && listState.firstVisibleItemScrollOffset == 0
        }
    }
    var latestPhase by remember(draftKey) { mutableStateOf(LatestPhase.FirstNew) }
    // Sheets and pickers that cover the list join this gate as their groups move.
    // The message sheet and what it opens.
    var selected by remember(draftKey) { mutableStateOf<String?>(null) }
    // The custom card whose long press opened the actions: Edit then edits that card.
    var selectedEmbed by remember(draftKey) { mutableStateOf<String?>(null) }
    var editing by remember(draftKey) { mutableStateOf<MessageItem?>(null) }
    var editingEmbeds by remember(draftKey) { mutableStateOf<Pair<MessageItem, Int>?>(null) }
    var deleting by remember(draftKey) { mutableStateOf<MessageSheetResult.Delete?>(null) }
    var retrying by remember(draftKey) { mutableStateOf<MessageItem?>(null) }
    var showingPins by remember(draftKey) { mutableStateOf(false) }
    var reactionPeople by
        remember(draftKey) { mutableStateOf<Pair<String, FfiReactionEmoji?>?>(null) }
    val pins = rememberConversationPins(scope, channelId)
    // Another window in front (a dialog, the keyboard's own windows aside) means the list is not
    // being looked at, whichever screen state opened it.
    val windowFocused = androidx.compose.ui.platform.LocalWindowInfo.current.isWindowFocused
    val readingBlocked =
        overlayBlocking ||
            composer.covering ||
            !windowFocused ||
            viewedMedia != null ||
            selected != null ||
            editing != null ||
            editingEmbeds != null ||
            deleting != null ||
            retrying != null ||
            reactionPeople != null ||
            showingPins ||
            emojiPicker ||
            gifPicker ||
            showingMembers ||
            reactingTo != null
    val currentBlocked by rememberUpdatedState(readingBlocked)

    fun rowAt(index: Int): FfiTimelineItem = rows.newestFirst(index)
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

    PositionRows(
        window,
        rows,
        listState,
        viewportPhase,
        restoreAnchor = target,
        restoreOffsetPx = savedPosition?.offsetUnits?.toInt() ?: 0,
        windowOpen = windowOpening is WindowOpening.Open,
        live = live,
        nearBottom = { nearBottom },
        dispatch = ::dispatchViewport,
        onLanded = { highlighted = it },
    )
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
    // A focused window that paged down to the newest reopens live at what is shown, as desktop
    // does, so it follows new messages. The list keeps its place by row key across the swap.
    LaunchedEffect(window, live, window?.newerExhausted, openingNewer) {
        val current = window ?: return@LaunchedEffect
        if (live || openingNewer || !current.newerExhausted) return@LaunchedEffect
        val shownId =
            listState.layoutInfo.visibleItemsInfo
                .mapNotNull { it.key as? String }
                .firstOrNull(::isMessageKey) ?: return@LaunchedEffect
        open(FfiTimelineOpen.LiveAt(shownId))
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

    val currentSeeking by rememberUpdatedState(seeking)
    ReportReading(
        window,
        listState,
        canReport = {
            viewportCanReport(viewportPhase) && !currentBlocked && !currentSeeking
        },
        onReported = {
            if (nearBottom) {
                dispatchViewport(ViewportEvent.NearBottomChanged(true))
                if (latestPhase == LatestPhase.Latest) latestPhase = LatestPhase.FirstNew
            }
        },
        onSettled = { id, offsetPx ->
            runCatching {
                scope.session.saveReadingPosition(
                    channelId,
                    FfiReadingPosition(id, offsetPx.toLong()),
                )
            }
        },
    )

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
                is TimelineInteraction.Select -> {
                    keyboard?.hide()
                    selected = action.id
                    selectedEmbed = action.embed
                }
                is TimelineInteraction.React ->
                    scope.work.launch {
                        scope.setReaction(
                            channelId,
                            action.id,
                            action.reaction.emoji(),
                            !action.reaction.mine,
                        )
                    }
                is TimelineInteraction.People ->
                    reactionPeople = action.id to action.reaction.emoji()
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
            ConversationRows(
                scope,
                window,
                rows,
                listState,
                refused = refused,
                channelName = channelName,
                contentPadding =
                    PaddingValues(top = headerHeight + 8.dp, bottom = composerHeight + 8.dp),
                highlighted = highlighted,
                interactive = !overlayBlocking && viewedMedia == null,
                activePlayer = activeMedia,
                interactions = routed,
                onBounds = { listBounds = it },
                viewport = listBounds,
            )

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

            ConversationHeader(
                scope,
                channelName,
                channelTopic,
                direct,
                descriptionExpanded,
                onToggleDescription = {
                    descriptionTouched = true
                    descriptionExpanded = !descriptionExpanded
                },
                onBack = onBack,
                onPins = {
                    keyboard?.hide()
                    focus.clearFocus()
                    showingPins = true
                },
                onMembers = {
                    keyboard?.hide()
                    showingMembers = true
                },
                onHeight = { headerHeight = it },
            )
            val clearsCatchUp =
                appearance.catchUpHourglass &&
                    nearBottom &&
                    latestPhase == LatestPhase.ClearCatchUp &&
                    catchUp != null
            ConversationShortcuts(
                composerHeight = composerHeight,
                hourglass = appearance.catchUpHourglass && catchUp != null,
                latest =
                    (!nearBottom || !live || appearance.catchUpHourglass && catchUp != null) &&
                        rows.isNotEmpty(),
                arrivals = arrivals,
                latestLabel =
                    if (clearsCatchUp) ui(R.string.clear_catch_up_block)
                    else if (arrivals > 0 && latestPhase == LatestPhase.FirstNew)
                        ui(R.string.go_to_first_new_message)
                    else ui(R.string.latest_messages),
                onHourglass = {
                    latestPhase = LatestPhase.FirstNew
                    focus.clearFocus()
                    keyboard?.hide()
                    window?.let { from -> open(FfiTimelineOpen.Live) { from.seekCatchUp() } }
                },
                onLatest = ::latestMessages,
            )
            ConversationComposerBar(
                scope,
                channelId,
                channelName,
                direct,
                composer,
                rows,
                opening = openingNewer,
                seeking = seeking,
                focusRequester = composerFocus,
                onCancelOpening = { jumpToLatest() },
                onOpenOriginal = ::openOriginal,
                onSent = { jumpToLatest() },
                onEmoji = {
                    keyboard?.hide()
                    emojiPicker = true
                },
                onGif = {
                    keyboard?.hide()
                    gifPicker = true
                },
                onHeight = { composerHeight = it },
            )
            if (emojiPicker)
                FloatingEmojiPicker(
                    scope = scope,
                    query = pickerSearch,
                    onQueryChange = { pickerSearch = it },
                    searchFocusRequested = pickerSearchRequested,
                    onSearchFocus = { pickerSearchRequested = true },
                    onClose = ::closeEmojiPicker,
                    onPick = { emoji ->
                        val token = emoji.composerToken(scope)
                        if (token.isNotEmpty()) composer.update(composer.draft.insert(token))
                    },
                    onDetail = { pickerDetail = it },
                    modifier =
                        Modifier.align(Alignment.BottomCenter)
                            .fillMaxWidth()
                            .fillMaxHeight()
                            // Equal 8 dp gaps below the header pill and above the composer.
                            .padding(top = headerHeight + 8.dp, bottom = composerHeight + 8.dp)
                            .zIndex(5f),
                )
        }
    }
    selected?.let { id ->
        val message = rows.firstNotNullOfOrNull { row ->
            row.takeIf { it.messageId() == id }?.let { window?.item(it) }
        }
        if (message == null) selected = null
        else
            MessageActionsSheet(
                scope,
                channelId,
                message,
                pins,
                embed = selectedEmbed,
                onDismiss = { selected = null },
            ) { result ->
                when (result) {
                    is MessageSheetResult.Reply ->
                        currentInteraction.value(TimelineInteraction.Reply(result.id))
                    is MessageSheetResult.Edit -> editing = result.message
                    is MessageSheetResult.EditEmbeds ->
                        editingEmbeds = result.message to result.index
                    is MessageSheetResult.Delete -> deleting = result
                    is MessageSheetResult.Retry -> retrying = result.message
                    is MessageSheetResult.Reactions -> reactionPeople = result.message.id to null
                    is MessageSheetResult.MoreReactions -> reactingTo = result.id
                }
            }
    }
    editing?.let { EditMessageSheet(scope, channelId, it) { editing = null } }
    editingEmbeds?.let { (message, index) ->
        EditMessageEmbeds(scope, channelId, message, index) { editingEmbeds = null }
    }
    deleting?.let { DeleteMessageDialog(scope, channelId, it.message, it.by) { deleting = null } }
    retrying?.let { RetrySendingDialog(scope, it) { retrying = null } }
    pickerDetail?.let { id -> StickerDetails(scope, id) { pickerDetail = null } }
    if (showingMembers)
        MembersSheet(
            scope,
            serverName,
            onDismiss = { showingMembers = false },
            onProfile = { openProfile(it) },
        )
    if (gifPicker)
        GifPicker(scope, onDismiss = { gifPicker = false }) { choice ->
            gifPicker = false
            composer.sendGif(choice) { jumpToLatest() }
        }
    reactingTo?.let { id ->
        EmojiPicker(scope, onDismiss = { reactingTo = null }) { emoji ->
            reactingTo = null
            scope.work.launch { scope.setReaction(channelId, id, emoji, add = true) }
        }
    }
    if (showingPins)
        PinnedMessages(
            scope,
            channelId,
            channelName,
            pins,
            onDismiss = { showingPins = false },
            onOpen = ::openOriginal,
        )
    reactionPeople?.let { (id, emoji) ->
        val message = rows.firstNotNullOfOrNull { row ->
            row.takeIf { it.messageId() == id }?.let { window?.item(it) }
        }
        if (message == null) reactionPeople = null
        else ReactionPeople(scope, channelId, message, emoji) { reactionPeople = null }
    }
    viewedMedia?.let { media ->
        CompositionLocalProvider(LocalPlaybackBookmarks provides playbackBookmarks) {
            MediaViewer(media) { viewedMedia = null }
        }
    }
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
