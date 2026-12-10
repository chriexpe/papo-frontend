package io.github.chriexpe.papo.compose

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** The viewer owns the original SDK observation independently of a lazy row or detached panel. */
internal typealias OpenSdkMedia =
    (FfiMessage, SdkMessageMediaItem, suspend () -> FfiSourceMessageSubscription) -> Unit

internal val LocalSdkInlinePlayer = compositionLocalOf<MutableState<Any?>?> { null }
internal val LocalOpenSdkMedia = compositionLocalOf<OpenSdkMedia> { { _, _, _ -> } }

@Composable
internal fun SdkMediaHost(session: FfiSession, content: @Composable () -> Unit) {
    val scope = rememberCoroutineScope()
    val inlinePlayer = remember(session) { mutableStateOf<Any?>(null) }
    var opened by remember(session) { mutableStateOf<Pair<Any, SdkMessageMediaItem>?>(null) }
    var openingFailed by remember(session) { mutableStateOf(false) }
    var observation by remember(session) { mutableStateOf<Job?>(null) }
    DisposableEffect(session) { onDispose { observation?.cancel() } }
    val open: OpenSdkMedia = { message, item, observe ->
        observation?.cancel()
        opened = null
        openingFailed = false
        val request = Any()
        // Start capturing before the click's caller can dismiss its source panel.
        observation =
            scope.launch(start = CoroutineStart.UNDISPATCHED) {
                var subscription: FfiSourceMessageSubscription? = null
                var presented = false
                try {
                    if (!message.retainsViewerSource(item)) {
                        openingFailed = true
                        return@launch
                    }
                    val original = observe()
                    subscription = original
                    opened = request to item
                    presented = true
                    while (true) {
                        val replacement = original.next() ?: break
                        val retained = replacement.use { it.retainsViewerSource(item) }
                        if (!retained) break
                    }
                } catch (canceled: CancellationException) {
                    throw canceled
                } catch (_: Exception) {
                    // Failed opening is visible; later source revocation simply closes the viewer.
                    if (!presented) openingFailed = true
                } finally {
                    subscription?.use { it.cancel() }
                    if (opened?.first === request) opened = null
                }
            }
    }
    CompositionLocalProvider(
        LocalOpenSdkMedia provides open,
        LocalSdkInlinePlayer provides inlinePlayer,
        content = content,
    )
    if (openingFailed)
        AlertDialog(
            onDismissRequest = { openingFailed = false },
            title = { Text(ui(R.string.media_unavailable)) },
            confirmButton = {
                TextButton(onClick = { openingFailed = false }) { Text(ui(R.string.close)) }
            },
        )
    opened?.second?.let { item ->
        val dimensions =
            when (val size = item.size) {
                is FfiMediaSize.Exact -> size.widthPx.toInt() to size.heightPx.toInt()
                is FfiMediaSize.Shape -> size.widthPx.toInt() to size.heightPx.toInt()
                FfiMediaSize.Unknown -> 0 to 0
            }
        MediaViewer(
            SdkMediaInput.Source(session, item.source),
            "sdk-viewer/${item.source.hashCode()}",
            item.title,
            when (item.kind) {
                FfiAttachmentKind.IMAGE -> "image"
                FfiAttachmentKind.GIF -> "gif"
                FfiAttachmentKind.VIDEO -> "video"
                FfiAttachmentKind.AUDIO -> "audio"
                FfiAttachmentKind.FILE -> "file"
            },
            onClose = {
                opened = null
                observation?.cancel()
            },
            playback = item.playback,
            mime = item.mime,
            width = dimensions.first,
            height = dimensions.second,
            poster = item.poster?.let { SdkMediaInput.Source(session, it) },
        )
    }
}
