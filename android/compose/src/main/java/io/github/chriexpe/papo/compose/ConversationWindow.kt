@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListState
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
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.readingDeliveries
import java.time.ZoneId
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A native navigation request; history, coverage, cursors and read state stay in the SDK. */
private data class WindowRequest(
    val opening: FfiTimelineOpen? = null,
    val position: FfiReadingPosition? = null,
    val catchUp: Boolean = false,
    val attempt: Int = 0,
)

/**
 * Owns the displayed SDK window and native scroll position. There is no history cache or read retry
 * owner here. A replacement is adopted only after opening succeeds against the original session.
 */
@Composable
internal fun ConversationWindow(
    session: FfiSession,
    channelId: String,
    requestedOpen: FfiTimelineOpen?,
    onOpenHandled: () -> Unit,
    covered: Boolean,
    contentPadding: PaddingValues,
    modifier: Modifier = Modifier,
    onFailure: () -> Unit,
    message:
        @Composable
        (
            FfiTimeline,
            FfiTimelineItem.Message,
            FfiTimelineItem.Message?,
            FfiTimelineItem.Message?,
            (FfiTimelineOpen) -> Unit,
        ) -> Unit,
    outgoing: @Composable (FfiTimelineItem.LocalEcho) -> Unit,
    listHost:
        @Composable
        (
            androidx.compose.foundation.lazy.LazyListState,
            List<String>,
            @Composable () -> Unit,
        ) -> Unit =
        { _, _, content ->
            content()
        },
) {
    val openNewest = LocalClientPreferences.current.openNewest
    val config = remember {
        FfiTimelineConfig(50u, 32u, FfiTimeZone.Iana(ZoneId.systemDefault().id))
    }
    var request by remember(session, channelId) { mutableStateOf(WindowRequest()) }
    var window by remember(session, channelId) { mutableStateOf<FfiTimeline?>(null) }
    var focused by remember(session, channelId) { mutableStateOf(false) }
    var scrollTarget by remember(session, channelId) { mutableStateOf<FfiReadingPosition?>(null) }
    var backPosition by remember(session, channelId) { mutableStateOf<FfiReadingPosition?>(null) }
    var canReturn by remember(session, channelId) { mutableStateOf(false) }
    var busy by remember(session, channelId) { mutableStateOf(true) }
    var failed by remember(session, channelId) { mutableStateOf(false) }
    var anchorMissing by remember(session, channelId) { mutableStateOf(false) }
    var firstArrivalVisited by remember(session, channelId) { mutableStateOf(false) }

    fun navigate(opening: FfiTimelineOpen) {
        if (busy) return
        try {
            if (!canReturn) backPosition = session.readingPosition(channelId)
            canReturn = opening != FfiTimelineOpen.Live
            request = WindowRequest(opening, attempt = request.attempt + 1)
        } catch (_: Exception) {
            failed = true
            onFailure()
        }
    }

    LaunchedEffect(session, channelId, requestedOpen) {
        requestedOpen?.let {
            try {
                backPosition = session.readingPosition(channelId)
                canReturn = it != FfiTimelineOpen.Live
                request = WindowRequest(it, attempt = request.attempt + 1)
            } catch (_: Exception) {
                failed = true
                onFailure()
            } finally {
                onOpenHandled()
            }
        }
    }
    BackHandler(canReturn) {
        val saved = backPosition
        request =
            WindowRequest(
                saved?.let { FfiTimelineOpen.LiveAt(it.messageId) } ?: FfiTimelineOpen.Live,
                saved,
                attempt = request.attempt + 1,
            )
        canReturn = false
    }
    val openingRequest = request
    LaunchedEffect(session, channelId, openingRequest) {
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
                openingRequest.position
                    ?: if (openingRequest.opening == null && !openNewest)
                        session.readingPosition(channelId)
                    else null
            val opening =
                openingRequest.opening
                    ?: saved?.let { FfiTimelineOpen.LiveAt(it.messageId) }
                    ?: FfiTimelineOpen.Live
            unadopted =
                if (openingRequest.catchUp) {
                    val original = window ?: return@LaunchedEffect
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
                        val anchor = (opening as? FfiTimelineOpen.LiveAt)?.messageId ?: throw tooFar
                        opensFocused = true
                        session.openTimeline(channelId, FfiTimelineOpen.FocusedAt(anchor), config)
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
                val list = rememberLazyListState()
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
                DisposableEffect(current, rows, reading, owner) {
                    val observation =
                        current
                            .readingDeliveries()
                            .collectWhileActive(
                                owner,
                                onFailure = { windowFailure() },
                                apply = { delivery ->
                                    reading.value =
                                        when (delivery) {
                                            is TimelineReadingDelivery.Initial -> delivery.state
                                            is TimelineReadingDelivery.Change ->
                                                when (val event = delivery.event) {
                                                    is FfiTimelineReadingEvent.Update -> event.state
                                                    is FfiTimelineReadingEvent.Closed -> null
                                                }
                                        }
                                },
                            )
                    onDispose {
                        observation.cancel()
                        rows.close()
                    }
                }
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
                }
                listHost(
                    list,
                    rows.rows.items.mapIndexed { index, item -> item.nativeKey(index) },
                ) {
                    ConversationHistory(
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
                        message = { item, previous, next ->
                            message(current, item, previous, next, ::navigate)
                        },
                        outgoing = outgoing,
                    )
                }
                ConversationViewport(
                    session,
                    channelId,
                    current,
                    rows,
                    list,
                    ready = restored && !busy && !failed,
                    covered = covered,
                    onFailure = { actionFailure() },
                )
                ConversationPaging(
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
                val scope = rememberCoroutineScope()
                ConversationReadingButtons(
                    reading.value,
                    busy,
                    Modifier.align(Alignment.BottomEnd)
                        .padding(end = 16.dp, bottom = contentPadding.calculateBottomPadding()),
                    showLatest = focused || firstArrivalVisited || !atBottom,
                    onCatchUp = {
                        if (!busy) {
                            try {
                                backPosition = session.readingPosition(channelId)
                                canReturn = true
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
                            } catch (cancellation: CancellationException) {
                                throw cancellation
                            } catch (_: Exception) {
                                actionFailure()
                            }
                        }
                    },
                    onArrivals = {
                        val first = reading.value?.arrivals?.oldestUnseen
                        if (!firstArrivalVisited && first != null) {
                            firstArrivalVisited = true
                            navigate(FfiTimelineOpen.Focused(first))
                        } else {
                            firstArrivalVisited = false
                            navigate(FfiTimelineOpen.Live)
                        }
                    },
                )
            }
        }
        if (busy) CircularProgressIndicator(Modifier.align(Alignment.Center))
        if (failed)
            HistoryWindowFailure(
                anchorMissing,
                Modifier.align(Alignment.Center).padding(24.dp),
                retry = { request = request.copy(attempt = request.attempt + 1) },
                latest = { navigate(FfiTimelineOpen.Live) },
            )
    }
}
