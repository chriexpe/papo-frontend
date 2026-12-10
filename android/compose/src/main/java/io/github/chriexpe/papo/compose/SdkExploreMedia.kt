@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package io.github.chriexpe.papo.compose

import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.media3.datasource.AssetDataSource
import androidx.media3.datasource.DataSource
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.flowOf

/** A fixed bundled asset selected by a local sample's already-classified shared display row. */
internal data class ExploreMedia(
    val item: SdkMessageMediaItem,
    val asset: String,
    val poster: String? = null,
)

internal fun exploreMedia(item: SdkMessageMediaItem): ExploreMedia? {
    val id =
        when (val source = item.source) {
            is FfiMediaSource.Attachment -> source.id
            is FfiMediaSource.Thumbnail -> source.id
            is FfiMediaSource.EmbedImage -> source.embed
            is FfiMediaSource.EmbedVideo -> source.embed
            else -> return null
        }
    val asset =
        if (item.source is FfiMediaSource.EmbedVideo && id == exploreId(3103)) "demo/clip.mp4"
        else exploreAsset(id) ?: return null
    val poster =
        when (val source = item.poster) {
            is FfiMediaSource.Thumbnail -> exploreAsset(source.id)
            is FfiMediaSource.EmbedImage -> exploreAsset(source.embed)
            else -> null
        }
    return ExploreMedia(item, asset, poster)
}

@Composable
internal fun ExploreAvatar(
    name: String,
    portrait: Boolean,
    modifier: Modifier = Modifier,
    shape: Shape = CircleShape,
) {
    val context = LocalContext.current
    var loaded by remember(name, portrait) { mutableStateOf(false) }
    Box(
        modifier.size(40.dp).clip(shape).semantics {
            contentDescription = ui(R.string.member_avatar, name)
            stateDescription = if (loaded) ui(R.string.avatar_loaded) else uiLabel("Initials")
        },
        contentAlignment = Alignment.Center,
    ) {
        if (!loaded) Avatar(name, Modifier.fillMaxSize(), shape)
        if (portrait)
            ManagedAsyncImage(
                remember {
                    CachedImage("local-sample/portrait") {
                        context.assets.open("demo/portrait.png")
                    }
                },
                null,
                MediaImages.loader(context),
                Modifier.fillMaxSize(),
                ContentScale.Crop,
                onSuccess = { loaded = true },
                onError = { loaded = false },
                eager = true,
            )
    }
}

@Composable
internal fun BoxScope.ExploreImage(
    asset: String,
    title: String,
    onOpen: (() -> Unit)? = null,
    onActions: (() -> Unit)? = null,
) {
    val context = LocalContext.current
    val source =
        remember(asset) { CachedImage("local-sample/$asset") { context.assets.open(asset) } }
    NativeMediaImage(asset, title, { flowOf(source) }, onOpen, onActions)
}

/** Shared classification and existing native decoder/player leaves, with no media/session grant. */
@Composable
internal fun ExploreMediaTile(
    media: ExploreMedia,
    onOpen: (ExploreMedia) -> Unit,
    onUnavailable: () -> Unit,
) {
    val item = media.item
    var revealed by rememberSaveable(media.asset, item.hidden) { mutableStateOf(false) }
    val sensitive = item.hidden && !revealed
    if (item.blocked || sensitive) {
        ReservedMedia(
            0,
            0,
            tag = "explore-attachment-${media.asset}",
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
                    Modifier.padding(top = 8.dp),
                )
                if (sensitive && !item.blocked)
                    TextButton(onClick = { revealed = true }) { Text(ui(R.string.show_media)) }
            }
        }
        return
    }
    val (width, height) = item.size.dimensions()
    when (item.kind) {
        FfiAttachmentKind.IMAGE,
        FfiAttachmentKind.GIF ->
            ReservedMedia(width, height, fallback = 4f / 3f, tag = "sdk-message-media") {
                ExploreImage(media.asset, item.title, { onOpen(media) }, onUnavailable)
                if (item.kind == FfiAttachmentKind.GIF)
                    IconButton(
                        onClick = onUnavailable,
                        modifier = Modifier.align(Alignment.TopEnd).padding(4.dp).size(48.dp),
                    ) {
                        Icon(Icons.Outlined.StarBorder, ui(R.string.favorite_gif))
                    }
            }
        FfiAttachmentKind.VIDEO,
        FfiAttachmentKind.AUDIO -> {
            val player = LocalSdkInlinePlayer.current ?: remember { mutableStateOf<Any?>(null) }
            val active = player.value == item.source
            val audio = item.kind == FfiAttachmentKind.AUDIO
            var ratio by
                remember(media.asset, width, height) {
                    mutableStateOf(if (width > 0 && height > 0) width.toFloat() / height else null)
                }
            val content: @Composable BoxScope.() -> Unit = {
                val frame = LocalMediaFrame.current
                ExplorePlayable(
                    media,
                    active,
                    { player.value = item.source },
                    onRatio = {
                        ratio = it
                        frame?.reportVideoRatio(it)
                    },
                    onExpand = {
                        player.value = null
                        onOpen(media)
                    },
                    onFullscreen = { onOpen(media.copy(item = item.copy(playback = it))) },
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
                                    onClick = { player.value = item.source },
                                    onLongClick = onUnavailable,
                                    onLongClickLabel = ui(R.string.message_actions),
                                ),
                            content = content,
                        )
                    }
                }
        }
        FfiAttachmentKind.FILE -> {
            var error by remember(media.asset) { mutableStateOf("") }
            NativeFileTile(item.title, item.sizeBytes, false, true, error) {
                error = ui(R.string.sdk_explore_action_gap)
            }
        }
    }
}

@Composable
internal fun BoxScope.ExplorePlayable(
    media: ExploreMedia,
    active: Boolean,
    activate: () -> Unit,
    onRatio: (Float) -> Unit = {},
    onExpand: (() -> Unit)? = null,
    onFullscreen: ((PlaybackHandle) -> Unit)? = null,
    fullscreen: Boolean = false,
    scale: Float = 1f,
    pan: androidx.compose.ui.geometry.Offset = androidx.compose.ui.geometry.Offset.Zero,
    onControls: (Boolean) -> Unit = {},
) {
    val context = LocalContext.current
    val audio = media.item.kind == FfiAttachmentKind.AUDIO
    val waveform by
        produceState(WaveformState(), media.asset, audio) {
            if (audio) {
                try {
                    value =
                        context.assets.openFd(media.asset).use {
                            WaveformState(AudioWaveformDecoder.decode(it))
                        }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    value = WaveformState(failed = true)
                }
            }
        }
    NativePlayableMedia(
        media.item.source to media.asset,
        openSource = {
            NativePlaybackSource(
                Uri.parse("asset:///${media.asset}"),
                DataSource.Factory { AssetDataSource(context) },
            )
        },
        id = "local-sample/${media.item.source}",
        title = media.item.title,
        active = active,
        activate = activate,
        audio = audio,
        poster = { media.poster?.let { ExploreImage(it, media.item.title) } },
        waveform = waveform,
        onVideoRatio = onRatio,
        onExpand = onExpand,
        videoScale = scale,
        videoPan = pan,
        handoff = media.item.playback,
        fullscreen = fullscreen,
        onFullscreen = onFullscreen,
        onControlsVisible = onControls,
        viewed = fullscreen,
    )
}
