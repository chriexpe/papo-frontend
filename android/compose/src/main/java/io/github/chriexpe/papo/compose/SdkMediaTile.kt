@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException

/** Original image, blocked/spoiler and 104dp audio geometry over the SDK's classified media. */
@Composable
internal fun SdkMediaTile(
    owner: SdkSessionOwner,
    item: SdkMessageMediaItem,
    onOpen: (SdkMessageMediaItem) -> Unit,
    onActions: () -> Unit = {},
) {
    var revealed by rememberSaveable(owner, item.source, item.hidden) { mutableStateOf(false) }
    val sensitive = item.hidden && !revealed
    if (item.blocked || sensitive) {
        ReservedMedia(
            0,
            0,
            tag = "attachment-${item.source.hashCode()}",
            background = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            Column(
                Modifier.align(Alignment.Center).padding(20.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(
                    if (sensitive && !item.blocked) Icons.Outlined.VisibilityOff
                    else Icons.Outlined.Shield,
                    null,
                )
                Text(
                    if (item.blocked) ui(R.string.media_unavailable)
                    else if (item.spoiler) ui(R.string.attachment_spoiler)
                    else ui(R.string.sensitive_media),
                    modifier = Modifier.padding(top = 8.dp),
                )
                if (sensitive && !item.blocked)
                    TextButton(onClick = { revealed = true }) { Text(ui(R.string.show_media)) }
            }
        }
        return
    }
    val input = remember(owner, item.source) { SdkMediaInput.Source(owner, item.source) }
    val (width, height) = item.size.dimensions()
    when (item.kind) {
        FfiAttachmentKind.IMAGE,
        FfiAttachmentKind.GIF ->
            ReservedMedia(width, height, fallback = 4f / 3f, tag = "sdk-message-media") {
                MediaImage(input, item.title, onClick = { onOpen(item) }, onActions = onActions)
                if (item.gif != null || item.ownedGif != null)
                    SdkGifStar(owner, item, Modifier.align(Alignment.TopEnd))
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
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (_: Exception) {
                            value = WaveformState(failed = true)
                        }
                }
            var ratio by
                remember(input, width, height) {
                    mutableStateOf(if (width > 0 && height > 0) width.toFloat() / height else null)
                }
            val id = remember(input) { sdkMediaImage(input).identity }
            val content: @Composable BoxScope.() -> Unit = {
                val frame = LocalMediaFrame.current
                PlayableMedia(
                    input,
                    id,
                    item.title,
                    active,
                    { player.value = input },
                    audio,
                    poster = item.poster?.let { SdkMediaInput.Source(owner, it) },
                    deriveVideoPoster = !audio && item.poster == null,
                    waveform = waveform,
                    onVideoRatio = {
                        ratio = it
                        frame?.reportVideoRatio(it)
                    },
                    onExpand = {
                        player.value = null
                        onOpen(item)
                    },
                    onFullscreen = { onOpen(item.copy(playback = it)) },
                )
            }
            if (audio)
                Box(
                    Modifier.fillMaxWidth()
                        .height(104.dp)
                        .testTag("sdk-message-audio")
                        .clip(RoundedCornerShape(14.dp))
                        .background(MaterialTheme.colorScheme.surfaceContainer),
                    content = content,
                )
            else
                ReservedMedia(width, height, tag = "sdk-message-playback") {
                    FittedMediaContent(ratio) {
                        Box(
                            Modifier.fillMaxSize()
                                .combinedClickable(
                                    onClick = { player.value = input },
                                    onLongClick = onActions,
                                    onLongClickLabel = ui(R.string.message_actions),
                                ),
                            content = content,
                        )
                    }
                }
        }
        FfiAttachmentKind.FILE -> SdkFileTile(owner, item)
    }
}
