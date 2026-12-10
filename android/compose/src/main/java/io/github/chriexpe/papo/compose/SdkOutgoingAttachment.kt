@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * A visible local tile explicitly captures its original SDK source; observed metadata grants none.
 */
@Composable
internal fun SdkOutgoingAttachment(
    owner: SdkSessionOwner,
    operationId: String,
    index: UInt,
    metadata: FfiOutgoingAttachment,
    onActions: () -> Unit,
) {
    val scope = rememberSdkSurfaceScope(owner)
    var captured by
        remember(owner, operationId, index) { mutableStateOf<FfiOutgoingAttachment?>(null) }
    val observed = (metadata.payload as? FfiAttachmentPayload.Observed)?.metadata
    DisposableEffect(scope, operationId, index, observed?.availability) {
        val job = scope.launch {
            var owned: FfiOutgoingAttachment? = null
            captured = null
            try {
                withContext(Dispatchers.IO) {
                    owner.session.outgoing().use {
                        owned = it.captureAttachment(operationId, index)
                    }
                }
                captured = owned
                awaitCancellation()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                captured = null
            } finally {
                owned?.let { releaseComposerAttachments(listOf(it)) }
            }
        }
        onDispose { job.cancel() }
    }
    val staged = captured?.let { rememberAttachmentPreview(it.payload) }
    val kind by rememberSdkAttachmentKind(owner, staged, metadata.filename)
    val input = remember(owner, staged) { staged?.let { SdkMediaInput.Staged(owner, it) } }
    var revealed by
        rememberSaveable(owner, operationId, index, metadata.spoiler) { mutableStateOf(false) }
    if (metadata.spoiler && !revealed) {
        ReservedMedia(
            0,
            0,
            tag = "outgoing-spoiler-$operationId-$index",
            background = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            Column(
                Modifier.align(Alignment.Center).padding(20.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(Icons.Outlined.VisibilityOff, null)
                Text(ui(R.string.attachment_spoiler), Modifier.padding(top = 8.dp))
                TextButton(onClick = { revealed = true }) { Text(ui(R.string.show_media)) }
            }
        }
        return
    }
    val open = LocalOpenSdkOutgoingMedia.current
    when {
        input != null && kind in setOf(FfiAttachmentKind.IMAGE, FfiAttachmentKind.GIF) ->
            ReservedMedia(0, 0, fallback = 4f / 3f, tag = "outgoing-media-$operationId-$index") {
                MediaImage(
                    input,
                    metadata.filename,
                    onClick = { open(operationId, index, null) },
                    onActions = onActions,
                )
            }
        input != null && kind in setOf(FfiAttachmentKind.AUDIO, FfiAttachmentKind.VIDEO) -> {
            val audio = kind == FfiAttachmentKind.AUDIO
            val player = LocalSdkInlinePlayer.current ?: remember { mutableStateOf<Any?>(null) }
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
            var ratio by remember(input) { mutableStateOf<Float?>(null) }
            val content: @Composable BoxScope.() -> Unit = {
                val frame = LocalMediaFrame.current
                PlayableMedia(
                    input,
                    sdkMediaImage(input).identity,
                    metadata.filename,
                    player.value == input,
                    { player.value = input },
                    audio,
                    deriveVideoPoster = !audio,
                    waveform = waveform,
                    onVideoRatio = {
                        ratio = it
                        frame?.reportVideoRatio(it)
                    },
                    onExpand = {
                        player.value = null
                        open(operationId, index, null)
                    },
                    onFullscreen = { open(operationId, index, it) },
                )
            }
            if (audio)
                Box(
                    Modifier.fillMaxWidth()
                        .height(104.dp)
                        .clip(RoundedCornerShape(14.dp))
                        .background(MaterialTheme.colorScheme.surfaceContainer),
                    content = content,
                )
            else
                ReservedMedia(0, 0, tag = "outgoing-video-$operationId-$index") {
                    FittedMediaContent(ratio) {
                        Box(
                            Modifier.fillMaxSize()
                                .combinedClickable(
                                    onClick = { player.value = input },
                                    onLongClick = onActions,
                                ),
                            content = content,
                        )
                    }
                }
        }
        else ->
            SdkFileTile(
                owner,
                input,
                metadata.filename,
                "",
                observed?.sizeBytes?.coerceAtMost(Long.MAX_VALUE.toULong())?.toLong(),
            )
    }
}
