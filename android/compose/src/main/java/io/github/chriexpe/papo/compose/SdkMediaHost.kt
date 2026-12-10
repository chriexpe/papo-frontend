package io.github.chriexpe.papo.compose

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The viewer owns the original SDK observation independently of a lazy row or detached panel. */
internal typealias OpenSdkMedia =
    (FfiMessage, SdkMessageMediaItem, suspend () -> FfiSourceMessageSubscription) -> Unit

internal val LocalSdkMediaFailure = compositionLocalOf<((Int) -> Unit)?> { null }
internal val LocalSdkInlinePlayer = compositionLocalOf<MutableState<Any?>?> { null }
internal val LocalOpenSdkMedia = compositionLocalOf<OpenSdkMedia> { { _, _, _ -> } }
internal val LocalOpenSdkOutgoingMedia =
    compositionLocalOf<(String, UInt, PlaybackHandle?) -> Unit> { { _, _, _ -> } }

@Composable
internal fun SdkMediaHost(
    owner: SdkSessionOwner,
    onCovered: (Boolean) -> Unit = {},
    content: @Composable () -> Unit,
) {
    val scope = rememberSdkSurfaceScope(owner)
    val expressions = rememberSdkExpressions(owner)
    val catalog = rememberSdkEmojiCatalog(owner)
    val inlinePlayer = remember(owner) { mutableStateOf<Any?>(null) }
    var opened by remember(owner) { mutableStateOf<Pair<Any, SdkViewerMedia>?>(null) }
    var failure by remember(owner) { mutableStateOf<Int?>(null) }
    var opening by remember(owner) { mutableStateOf<Any?>(null) }
    var observation by remember(owner) { mutableStateOf<Job?>(null) }
    val covered by rememberUpdatedState(onCovered)
    SideEffect { covered(opening != null || opened != null || failure != null) }
    DisposableEffect(owner) {
        onDispose {
            observation?.cancel()
            covered(false)
        }
    }
    fun begin(): Any {
        observation?.cancel()
        opened = null
        failure = null
        return Any().also { opening = it }
    }
    val open: OpenSdkMedia = open@{ message, item, observe ->
        if (owner.isRetiring || !scope.isActive) return@open
        val request = begin()
        // Capture before the click's caller can dismiss its source panel.
        observation =
            scope.launch(start = CoroutineStart.UNDISPATCHED) {
                currentCoroutineContext().ensureActive()
                var subscription: FfiSourceMessageSubscription? = null
                var presented = false
                try {
                    val admitted = message.retainedViewerSource(item)
                    if (admitted == null) {
                        failure = R.string.media_unavailable
                        return@launch
                    }
                    val original = observe()
                    subscription = original
                    opened = request to admitted.viewer(owner)
                    if (opening === request) opening = null
                    presented = true
                    while (true) {
                        val replacement = original.next() ?: break
                        val retained = replacement.use { it.retainedViewerSource(item) } ?: break
                        opened = request to retained.viewer(owner)
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    if (!presented) failure = R.string.media_unavailable
                } finally {
                    subscription?.use { it.cancel() }
                    if (opening === request) opening = null
                    if (opened?.first === request) opened = null
                }
            }
    }
    val openOutgoing: (String, UInt, PlaybackHandle?) -> Unit =
        outgoing@{ operationId, index, playback ->
            if (owner.isRetiring || !scope.isActive) return@outgoing
            val request = begin()
            observation =
                scope.launch(start = CoroutineStart.UNDISPATCHED) {
                    currentCoroutineContext().ensureActive()
                    var attachment: FfiOutgoingAttachment? = null
                    var staged: FfiStagedAttachment? = null
                    var pending: FfiPendingAttachment? = null
                    try {
                        withContext(Dispatchers.IO) {
                            owner.session.outgoing().use {
                                attachment = it.captureAttachment(operationId, index)
                            }
                            val payload = checkNotNull(attachment).payload
                            staged =
                                when (payload) {
                                    is FfiAttachmentPayload.Snapshot ->
                                        payload.file.staged()
                                            ?: run {
                                                pending = payload.file.pending()
                                                pending?.wait()
                                            }
                                    else -> null
                                }
                        }
                        val captured = checkNotNull(attachment)
                        val input = SdkMediaInput.Staged(owner, checkNotNull(staged))
                        val kind = sdkAttachmentKind(input, captured.filename)
                        if (kind == FfiAttachmentKind.FILE) {
                            failure = R.string.media_unavailable
                            return@launch
                        }
                        opened =
                            request to
                                SdkViewerMedia(input, captured.filename, kind, playback = playback)
                        if (opening === request) opening = null
                        // Explicit capture pins this original even if the outbox sends or discards
                        // it.
                        awaitCancellation()
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        failure = R.string.media_unavailable
                    } finally {
                        if (opening === request) opening = null
                        if (opened?.first === request) opened = null
                        staged?.use { it.release() }
                        pending?.use { it.release() }
                        attachment?.let { releaseComposerAttachments(listOf(it)) }
                    }
                }
        }
    CompositionLocalProvider(
        LocalOpenSdkMedia provides open,
        LocalOpenSdkOutgoingMedia provides openOutgoing,
        LocalSdkInlinePlayer provides inlinePlayer,
        LocalSdkExpressions provides expressions,
        LocalSdkEmojiCatalog provides catalog,
        LocalSdkMediaFailure provides { failure = it },
    ) {
        content()
        if (failure != null)
            AlertDialog(
                onDismissRequest = { failure = null },
                title = { Text(ui(failure ?: R.string.media_unavailable)) },
                confirmButton = {
                    TextButton(onClick = { failure = null }) { Text(ui(R.string.close)) }
                },
            )
        opened?.second?.let { media ->
            SdkOpenedMedia(owner, media) {
                opened = null
                observation?.cancel()
            }
        }
    }
}
