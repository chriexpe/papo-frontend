@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.ExperimentalFoundationApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.TimelineReadingDelivery
import com.papo.sdk.TimelineState
import com.papo.sdk.generated.*
import com.papo.sdk.readingDeliveries
import java.time.ZoneId
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A native navigation request; history, coverage, cursors and read state stay in the SDK. */
private data class WindowRequest(
    val opening: FfiTimelineOpen? = null,
    val catchUp: Boolean = false,
    val attempt: Int = 0,
)

/**
 * Owns the displayed SDK window and native scroll position. There is no history cache or read retry
 * owner here. A replacement is adopted only after opening succeeds against the original session.
 */
@Composable
internal fun ConversationWindow(
    sessionOwner: SdkSessionOwner,
    channelId: String,
    requestedOpen: FfiTimelineOpen?,
    onOpenHandled: () -> Unit,
    requestedLocalId: String?,
    onLocalHandled: () -> Unit,
    mentions: FfiUnreadCount?,
    onMentions: () -> Unit,
    covered: Boolean,
    contentPadding: PaddingValues,
    modifier: Modifier = Modifier,
    onFailure: () -> Unit,
    empty: @Composable () -> Unit,
    message:
        @Composable
        (
            FfiTimeline,
            FfiTimelineItem.Message,
            FfiTimelineItem.Message?,
            FfiTimelineItem.Message?,
            Boolean,
            (FfiTimelineOpen) -> Unit,
        ) -> Unit,
    outgoing: @Composable (FfiTimeline, FfiTimelineItem.LocalEcho) -> Unit,
) {
    val session = sessionOwner.session
    val surfaceScope = rememberSdkSurfaceScope(sessionOwner)
    val openNewest = LocalClientPreferences.current.openNewest
    val config = remember {
        FfiTimelineConfig(50u, 32u, FfiTimeZone.Iana(ZoneId.systemDefault().id))
    }
    var request by remember(session, channelId) { mutableStateOf(WindowRequest(requestedOpen)) }
    var firstRequest by remember(session, channelId) { mutableStateOf(true) }
    var window by remember(session, channelId) { mutableStateOf<FfiTimeline?>(null) }
    var focused by remember(session, channelId) { mutableStateOf(false) }
    var scrollTarget by remember(session, channelId) { mutableStateOf<FfiReadingPosition?>(null) }
    var busy by remember(session, channelId) { mutableStateOf(true) }
    var failed by remember(session, channelId) { mutableStateOf(false) }
    var anchorMissing by remember(session, channelId) { mutableStateOf(false) }
    var latestPhase by
        remember(session, channelId) { mutableStateOf(LatestNavigation.FirstArrival) }

    fun navigate(opening: FfiTimelineOpen) {
        if (!busy) request = WindowRequest(opening, attempt = request.attempt + 1)
    }
    LaunchedEffect(session, channelId, requestedOpen) {
        if (firstRequest) firstRequest = false
        else requestedOpen?.let { request = WindowRequest(it, attempt = request.attempt + 1) }
        if (requestedOpen != null) onOpenHandled()
    }
    val openingRequest = request
    DisposableEffect(session, channelId, openingRequest) {
        val opening = surfaceScope.launch {
            busy = true
            failed = false
            anchorMissing = false
            var unadopted: FfiTimeline? = null
            var soughtPosition: FfiReadingPosition? = null
            var opensFocused =
                openingRequest.catchUp ||
                    openingRequest.opening is FfiTimelineOpen.Focused ||
                    openingRequest.opening is FfiTimelineOpen.FocusedAt
            try {
                val saved =
                    if (openingRequest.opening == null && !openNewest)
                        session.readingPosition(channelId)
                    else null
                val opening =
                    openingRequest.opening
                        ?: saved?.let { FfiTimelineOpen.LiveAt(it.messageId) }
                        ?: FfiTimelineOpen.Live
                unadopted =
                    if (openingRequest.catchUp) {
                        val original = window ?: return@launch
                        val seek = original.seekCatchUp(config)
                        try {
                            val found = seek.finish()
                            unadopted = found
                            val observer = found.subscribeReading()
                            try {
                                val target =
                                    observer.snapshot().catchUp?.startTargetId
                                        ?: error("Catch-up has no visible start")
                                soughtPosition = FfiReadingPosition(target, 0)
                            } finally {
                                observer.cancel()
                                observer.close()
                            }
                            found
                        } finally {
                            seek.cancel()
                            seek.close()
                        }
                    } else {
                        try {
                            session.openTimeline(channelId, opening, config)
                        } catch (tooFar: FfiTimelineException.AnchorTooFar) {
                            val anchor =
                                (opening as? FfiTimelineOpen.LiveAt)?.messageId ?: throw tooFar
                            opensFocused = true
                            session.openTimeline(
                                channelId,
                                FfiTimelineOpen.FocusedAt(anchor),
                                config,
                            )
                        }
                    }
                currentCoroutineContext().ensureActive()
                val previous = window
                scrollTarget =
                    soughtPosition
                        ?: saved
                        ?: when (opening) {
                            is FfiTimelineOpen.Focused -> FfiReadingPosition(opening.cursor.id, 0)
                            is FfiTimelineOpen.FocusedAt -> FfiReadingPosition(opening.messageId, 0)
                            is FfiTimelineOpen.LiveAt -> FfiReadingPosition(opening.messageId, 0)
                            FfiTimelineOpen.Live -> null
                        }
                focused = opensFocused
                window = unadopted
                unadopted = null
                withContext(NonCancellable + Dispatchers.Default) {
                    previous?.release()
                    previous?.close()
                }
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: FfiTimelineException.AnchorDeleted) {
                if (request === openingRequest) {
                    anchorMissing = true
                    failed = true
                }
            } catch (_: FfiTimelineException.FocusMissing) {
                if (request === openingRequest) {
                    anchorMissing = true
                    failed = true
                }
            } catch (_: Exception) {
                if (request === openingRequest) failed = true
            } finally {
                withContext(NonCancellable + Dispatchers.Default) {
                    unadopted?.release()
                    unadopted?.close()
                }
                if (request === openingRequest) busy = false
            }
        }
        onDispose { opening.cancel() }
    }
    DisposableEffect(session, channelId) {
        onDispose {
            val original = window
            window = null
            try {
                original?.release()
            } finally {
                original?.close()
            }
        }
    }
    Box(modifier.fillMaxSize()) {
        window?.let { current ->
            key(current) {
                val owner = LocalLifecycleOwner.current
                val lifecycleState by owner.lifecycle.currentStateFlow.collectAsState()
                val rows = remember(owner) { TimelineState() }
                val reading = remember(owner) { mutableStateOf<FfiTimelineReadingState?>(null) }
                val list =
                    rememberLazyListState(
                        cacheWindow =
                            remember {
                                LazyLayoutCacheWindow(aheadFraction = 2f, behindFraction = 2f)
                            }
                    )
                var highlighted by remember { mutableStateOf<String?>(null) }
                var restored by remember { mutableStateOf(false) }
                val initialPosition = remember(current) { scrollTarget }
                val atBottom by
                    remember(list) {
                        derivedStateOf {
                            list.firstVisibleItemIndex == 0 &&
                                list.firstVisibleItemScrollOffset == 0
                        }
                    }
                fun windowFailure() {
                    if (window === current) {
                        failed = true
                        onFailure()
                    }
                }
                fun actionFailure() {
                    if (window === current) onFailure()
                }
                val readingSource = remember(current) { current.readingDeliveries() }
                SdkSessionObservation(
                    sessionOwner,
                    readingSource,
                    onFailure = { windowFailure() },
                ) { delivery ->
                    reading.value =
                        when (delivery) {
                            is TimelineReadingDelivery.Initial -> delivery.state
                            is TimelineReadingDelivery.Change ->
                                when (val event = delivery.event) {
                                    is FfiTimelineReadingEvent.Update -> event.state
                                    is FfiTimelineReadingEvent.Closed -> null
                                }
                        }
                }
                DisposableEffect(rows) { onDispose { rows.close() } }
                LaunchedEffect(rows.closedReason) { if (rows.closedReason != null) windowFailure() }
                LaunchedEffect(current, rows, list) {
                    snapshotFlow { rows.stamp }.first { it != null }
                    val target = initialPosition
                    if (target != null) {
                        val index =
                            rows.rows.items.indexOfFirst {
                                it is FfiTimelineItem.Message && it.id == target.messageId
                            }
                        if (index < 0) {
                            if (window === current) {
                                anchorMissing = true
                                failed = true
                            }
                            return@LaunchedEffect
                        }
                        list.scrollToItem(
                            rows.rows.items.lastIndex - index,
                            target.offsetUnits
                                .coerceIn(Int.MIN_VALUE.toLong(), Int.MAX_VALUE.toLong())
                                .toInt(),
                        )
                    } else if (rows.rows.items.isNotEmpty()) list.scrollToItem(0)
                    withFrameNanos {}
                    restored = true
                    if (openingRequest.opening != null || openingRequest.catchUp)
                        highlighted = target?.messageId
                }
                LaunchedEffect(highlighted) {
                    if (highlighted != null) {
                        delay(1800)
                        highlighted = null
                    }
                }
                LaunchedEffect(current, requestedLocalId, busy) {
                    val local = requestedLocalId ?: return@LaunchedEffect
                    if (busy) return@LaunchedEffect
                    snapshotFlow { rows.stamp }.first { it != null }
                    val index =
                        rows.rows.items.indexOfFirst {
                            it is FfiTimelineItem.LocalEcho && it.id == local
                        }
                    if (index >= 0) {
                        list.animateScrollToItem(rows.rows.items.lastIndex - index)
                        onLocalHandled()
                    } else if (focused) navigate(FfiTimelineOpen.Live)
                    else {
                        actionFailure()
                        onLocalHandled()
                    }
                }
                ConversationHistory(
                    sessionOwner,
                    current,
                    rows,
                    list,
                    contentPadding,
                    reading,
                    onFailure = { windowFailure() },
                    followNewMessages =
                        restored &&
                            !busy &&
                            !covered &&
                            lifecycleState.isAtLeast(Lifecycle.State.RESUMED),
                    empty = empty,
                    message = { item, previous, next ->
                        message(current, item, previous, next, highlighted == item.id, ::navigate)
                    },
                    outgoing = { outgoing(current, it) },
                )
                SdkNotificationVisibility(
                    sessionOwner,
                    channelId,
                    visible =
                        restored &&
                            !busy &&
                            !failed &&
                            requestedLocalId == null &&
                            !covered &&
                            !rows.isClosed &&
                            rows.closedReason == null,
                )
                ConversationViewport(
                    sessionOwner,
                    channelId,
                    current,
                    rows,
                    list,
                    ready = restored && !busy && !failed && requestedLocalId == null,
                    covered = covered,
                    onFailure = { actionFailure() },
                )
                ConversationPaging(
                    sessionOwner,
                    current,
                    rows,
                    list,
                    restored &&
                        !busy &&
                        !failed &&
                        !covered &&
                        lifecycleState.isAtLeast(Lifecycle.State.STARTED),
                    { actionFailure() },
                )
                val scope = rememberSdkSurfaceScope(sessionOwner)
                LaunchedEffect(list.isScrollInProgress) {
                    if (list.isScrollInProgress && latestPhase == LatestNavigation.ClearCatchUp)
                        latestPhase = LatestNavigation.FirstArrival
                }
                ConversationReadingButtons(
                    reading.value,
                    busy,
                    Modifier.align(Alignment.BottomEnd)
                        .padding(
                            end =
                                LocalUiDimensions.current.composerPadding +
                                    LocalUiDimensions.current.surfaceInset,
                            bottom = contentPadding.calculateBottomPadding(),
                        ),
                    mentions = mentions,
                    onMentions = onMentions,
                    showLatest =
                        rows.rows.items.isNotEmpty() &&
                            (focused ||
                                !atBottom ||
                                (LocalClientPreferences.current.catchUpHourglass &&
                                    reading.value?.catchUp != null)),
                    clearCatchUp =
                        !focused && atBottom && latestPhase == LatestNavigation.ClearCatchUp,
                    firstArrival = latestPhase == LatestNavigation.FirstArrival,
                    onCatchUp = {
                        if (!busy) {
                            try {
                                latestPhase = LatestNavigation.FirstArrival
                                request =
                                    WindowRequest(catchUp = true, attempt = request.attempt + 1)
                            } catch (_: Exception) {
                                actionFailure()
                            }
                        }
                    },
                    onClearCatchUp = {
                        scope.launch {
                            try {
                                current.clearCatchUp()
                                latestPhase = LatestNavigation.FirstArrival
                            } catch (cancellation: CancellationException) {
                                throw cancellation
                            } catch (_: Exception) {
                                actionFailure()
                            }
                        }
                    },
                    onArrivals = {
                        val first = reading.value?.arrivals?.oldestUnseen
                        if (latestPhase == LatestNavigation.FirstArrival && first != null) {
                            latestPhase = LatestNavigation.Latest
                            navigate(FfiTimelineOpen.Focused(first))
                        } else {
                            latestPhase = LatestNavigation.ClearCatchUp
                            navigate(FfiTimelineOpen.Live)
                        }
                    },
                )
            }
        }
        if (busy)
            ConversationOpeningIndicator(
                openingRequest.catchUp,
                Modifier.align(Alignment.BottomCenter)
                    .padding(bottom = contentPadding.calculateBottomPadding())
                    .padding(horizontal = LocalUiDimensions.current.composerPadding),
            ) {
                request = WindowRequest(FfiTimelineOpen.Live, attempt = request.attempt + 1)
            }
        if (failed)
            HistoryWindowFailure(
                anchorMissing,
                Modifier.align(Alignment.Center).padding(24.dp),
                retry = { request = request.copy(attempt = request.attempt + 1) },
                latest = { navigate(FfiTimelineOpen.Live) },
            )
    }
}

private enum class LatestNavigation {
    FirstArrival,
    Latest,
    ClearCatchUp,
}
