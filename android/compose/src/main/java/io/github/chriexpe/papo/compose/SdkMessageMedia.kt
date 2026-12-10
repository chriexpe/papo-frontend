package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.InsertDriveFile
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Display fields travel beside, and never replace, the original SDK media selector. */
internal data class SdkMessageMediaItem(
    val source: FfiMediaSource,
    val kind: FfiAttachmentKind,
    val title: String,
    val size: FfiMediaSize = FfiMediaSize.Unknown,
    val mime: String = "",
    val poster: FfiMediaSource? = null,
    val hidden: Boolean = false,
    val blocked: Boolean = false,
    val playback: PlaybackHandle? = null,
)

internal fun FfiAttachment.mediaItem(): SdkMessageMediaItem? = id?.let {
    SdkMessageMediaItem(
        FfiMediaSource.Attachment(it),
        kind,
        originalFileName ?: ui(R.string.media),
        mediaSize,
        mimeType.orEmpty(),
        thumbnailId?.let { FfiMediaSource.Thumbnail(it) },
        hiddenUntilRevealed,
        moderation == FfiModeration.BLOCKED,
    )
}

internal fun FfiCardPicture.mediaItem(title: String) =
    SdkMessageMediaItem(source, kind, title, size, mime.orEmpty())

internal fun FfiDirectMedia.mediaItem() = SdkMessageMediaItem(source, kind, label)

@Composable
internal fun SdkMessageMedia(
    session: FfiSession,
    message: FfiMessage,
    direct: List<FfiDirectMedia>,
    onOpen: (SdkMessageMediaItem) -> Unit,
    onActions: () -> Unit,
) {
    val view = remember(message) { message.snapshot() }
    val previews = remember(message) { message.linkPreviews() }
    DisposableEffect(previews) {
        onDispose { previews.forEach { (it as? FfiLinkPreview.Card)?.card?.close() } }
    }
    Column(verticalArrangement = Arrangement.spacedBy(LocalMessageAppearance.current.contentGap)) {
        view.attachments.orEmpty().forEach { attachment ->
            attachment.mediaItem()?.let { item ->
                key(item.source) { SdkMediaTile(session, item, onOpen, onActions) }
            }
        }
        run {
            previews.forEach { preview -> SdkEmbedPreview(session, preview, onOpen, onActions) }
            direct.forEach { directMedia ->
                val item = directMedia.mediaItem()
                key(item.source) { SdkMediaTile(session, item, onOpen, onActions) }
            }
        }
    }
}

@Composable
internal fun SdkMediaTile(
    session: FfiSession,
    item: SdkMessageMediaItem,
    onOpen: (SdkMessageMediaItem) -> Unit,
    onActions: () -> Unit = {},
) {
    var revealed by remember(item.source, item.hidden) { mutableStateOf(false) }
    if (item.blocked) {
        Text(ui(R.string.media_unavailable), color = MaterialTheme.colorScheme.onSurfaceVariant)
        return
    }
    if (item.hidden && !revealed) {
        OutlinedButton(onClick = { revealed = true }) { Text(ui(R.string.show_media)) }
        return
    }
    val input = remember(session, item.source) { SdkMediaInput.Source(session, item.source) }
    val dimensions =
        when (val size = item.size) {
            is FfiMediaSize.Exact -> size.widthPx.toInt() to size.heightPx.toInt()
            is FfiMediaSize.Shape -> size.widthPx.toInt() to size.heightPx.toInt()
            FfiMediaSize.Unknown -> 0 to 0
        }
    when (item.kind) {
        FfiAttachmentKind.IMAGE,
        FfiAttachmentKind.GIF ->
            ReservedMedia(dimensions.first, dimensions.second, tag = "sdk-message-media") {
                MediaImage(input, item.title, onClick = { onOpen(item) }, onActions = onActions)
            }
        FfiAttachmentKind.VIDEO,
        FfiAttachmentKind.AUDIO -> {
            val player = LocalSdkInlinePlayer.current ?: remember { mutableStateOf<Any?>(null) }
            val active = player.value == input
            val audio = item.kind == FfiAttachmentKind.AUDIO
            val waveform by
                produceState(WaveformState(), input, audio) {
                    if (audio)
                        try {
                            value = WaveformState(AudioWaveformDecoder.decode(input))
                        } catch (canceled: CancellationException) {
                            throw canceled
                        } catch (_: Exception) {
                            value = WaveformState(failed = true)
                        }
                }
            ReservedMedia(
                dimensions.first,
                dimensions.second,
                fallback = if (audio) 4f else 16f / 9f,
                tag = "sdk-message-playback",
            ) {
                PlayableMedia(
                    input,
                    "sdk-media/${item.source.hashCode()}",
                    item.title,
                    active,
                    { player.value = input },
                    audio,
                    poster = item.poster?.let { SdkMediaInput.Source(session, it) },
                    waveform = waveform,
                    onVideoRatio = {},
                    onExpand = { onOpen(item) },
                    onFullscreen = { handle -> onOpen(item.copy(playback = handle)) },
                )
            }
        }
        FfiAttachmentKind.FILE -> SdkFileTile(session, item)
    }
}

@Composable
private fun SdkFileTile(session: FfiSession, item: SdkMessageMediaItem) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var saving by remember(item.source) { mutableStateOf(false) }
    var failed by remember(item.source) { mutableStateOf(false) }
    ListItem(
        headlineContent = { Text(item.title) },
        supportingContent = {
            if (failed)
                Text(ui(R.string.media_unavailable), color = MaterialTheme.colorScheme.error)
        },
        leadingContent = { Icon(Icons.Outlined.InsertDriveFile, null) },
        trailingContent = {
            IconButton(
                enabled = !saving,
                onClick = {
                    saving = true
                    failed = false
                    scope.launch {
                        try {
                            saveSdkMediaDownload(
                                context,
                                SdkMediaInput.Source(session, item.source),
                                item.title,
                                item.mime,
                            )
                        } catch (canceled: CancellationException) {
                            throw canceled
                        } catch (_: Exception) {
                            failed = true
                        } finally {
                            saving = false
                        }
                    }
                },
            ) {
                if (saving) CircularProgressIndicator(Modifier.size(20.dp))
                else Icon(Icons.Outlined.Download, ui(R.string.download_media))
            }
        },
    )
}
