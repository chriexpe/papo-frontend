@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.awaitCancellation

/** Existing native controls and player leases, independent of the source's domain owner. */
@Composable
internal fun BoxScope.NativePlayableMedia(
    sourceKey: Any,
    openSource: suspend () -> NativePlaybackSource,
    id: String,
    title: String,
    active: Boolean,
    activate: () -> Unit,
    audio: Boolean = false,
    poster: @Composable BoxScope.() -> Unit = {},
    waveform: WaveformState = WaveformState(),
    onVideoRatio: (Float) -> Unit = {},
    onExpand: (() -> Unit)? = null,
    videoScale: Float = 1f,
    videoPan: androidx.compose.ui.geometry.Offset = androidx.compose.ui.geometry.Offset.Zero,
    handoff: PlaybackHandle? = null,
    fullscreen: Boolean = false,
    onFullscreen: ((PlaybackHandle) -> Unit)? = null,
    onControlsVisible: (Boolean) -> Unit = {},
    viewed: Boolean = false,
) {
    val activity = rememberMediaActivity()
    Box(Modifier.fillMaxSize().then(activity.modifier)) {
        PlayableMediaContent(
            sourceKey,
            openSource,
            id,
            title,
            active && (activity.retained || handoff != null),
            activate,
            audio,
            poster,
            waveform,
            onVideoRatio,
            onExpand,
            videoScale,
            videoPan,
            handoff,
            fullscreen,
            onFullscreen,
            activity.visible,
            onControlsVisible,
            viewed,
        )
    }
}

@Composable
internal fun BoxScope.PlayButton(title: String, play: () -> Unit) {
    FilledIconButton(onClick = play, modifier = Modifier.align(Alignment.Center).size(56.dp)) {
        Icon(Icons.Outlined.PlayArrow, ui(R.string.play_named, title), Modifier.size(30.dp))
    }
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
private fun BoxScope.PlayableMediaContent(
    sourceKey: Any,
    openSource: suspend () -> NativePlaybackSource,
    id: String,
    title: String,
    active: Boolean,
    activate: () -> Unit,
    audio: Boolean,
    poster: @Composable BoxScope.() -> Unit,
    waveform: WaveformState,
    onVideoRatio: (Float) -> Unit,
    onExpand: (() -> Unit)?,
    videoScale: Float,
    videoPan: androidx.compose.ui.geometry.Offset,
    handoff: PlaybackHandle?,
    fullscreen: Boolean,
    onFullscreen: ((PlaybackHandle) -> Unit)?,
    mediaVisible: Boolean,
    onControlsVisible: (Boolean) -> Unit,
    viewed: Boolean,
) {
    var initialSeek by remember(id, sourceKey) { mutableStateOf<Float?>(null) }
    if (!active) {
        if (audio)
            Row(
                Modifier.fillMaxSize().padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                FilledIconButton(onClick = activate, modifier = Modifier.size(48.dp)) {
                    Icon(Icons.Outlined.PlayArrow, ui(R.string.play_named, title))
                }
                Column(Modifier.weight(1f)) {
                    Text(
                        title,
                        modifier =
                            Modifier.then(
                                if (onExpand != null)
                                    Modifier.clickable(
                                        onClickLabel = "Open $title",
                                        onClick = onExpand,
                                    )
                                else Modifier
                            ),
                        maxLines = 1,
                        overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    AudioWaveformSeek(
                        waveform,
                        0f,
                        waveform.data != null,
                        id,
                        {
                            initialSeek = it
                            activate()
                        },
                        Modifier.fillMaxWidth(),
                    )
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        Text("0:00", style = MaterialTheme.typography.labelSmall)
                        Text(
                            waveform.data?.durationMs?.let(::audioTime) ?: "—:—",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        else {
            poster()
            PlayButton(title, activate)
        }
        return
    }
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var error by remember(id, sourceKey) { mutableStateOf("") }
    var ready by
        remember(id, sourceKey) {
            mutableStateOf(
                handoff?.player?.playbackState in listOf(Player.STATE_READY, Player.STATE_ENDED)
            )
        }
    var retry by remember(id, sourceKey) { mutableStateOf(0) }
    val registry = LocalMediaVisibilityRegistry.current
    val row = LocalMediaRowId.current
    val retainedPlayback =
        remember(id, sourceKey, retry) {
            if (retry == 0) registry?.player(id)?.takeIf { it.sourceKey == sourceKey } else null
        }
    val existing = handoff?.takeIf { it.sourceKey == sourceKey } ?: retainedPlayback
    val sourceState = remember(id, sourceKey, retry) { mutableStateOf<NativePlaybackSource?>(null) }
    LaunchedEffect(id, sourceKey, retry) {
        val lease = Any()
        var acquired: NativePlaybackSource? = null
        try {
            val next = existing?.source ?: openSource()
            next.acquire(lease)
            acquired = next
            sourceState.value = next
            awaitCancellation()
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            error = ui(R.string.media_unavailable_tap_to_retry)
        } finally {
            acquired?.release(lease)
        }
    }
    val source = sourceState.value
    val bookmarks = LocalPlaybackBookmarks.current
    val playback =
        remember(source, existing) {
            existing
                ?: source?.let { request ->
                    val bookmark = bookmarks?.get(id)
                    val player =
                        ExoPlayer.Builder(context)
                            .setMediaSourceFactory(DefaultMediaSourceFactory(request.factory))
                            .build()
                            .apply {
                                setMediaItem(MediaItem.fromUri(request.uri))
                                bookmark?.let { seekTo(it.position) }
                                playWhenReady = false
                                prepare()
                            }
                    PlaybackHandle(player, request, bookmark?.playWhenVisible ?: true, sourceKey) {
                        bookmarks?.save(id, it)
                    }
                }
        }
    val player = playback?.player
    val owner = remember { Any() }
    DisposableEffect(player, lifecycle) {
        playback?.let { registry?.retainPlayer(id, row, it) }
        playback?.acquire(owner)
        val listener =
            object : Player.Listener {
                override fun onVideoSizeChanged(videoSize: androidx.media3.common.VideoSize) {
                    if (videoSize.width > 0 && videoSize.height > 0)
                        onVideoRatio(
                            videoSize.width.toFloat() * videoSize.pixelWidthHeightRatio /
                                videoSize.height
                        )
                }

                override fun onPlayerError(e: PlaybackException) {
                    error = ui(R.string.playback_failed_tap_to_retry)
                }

                override fun onPlaybackStateChanged(state: Int) {
                    ready = state == Player.STATE_READY || state == Player.STATE_ENDED
                    if (
                        state == Player.STATE_READY &&
                            initialSeek != null &&
                            player != null &&
                            player.duration > 0
                    ) {
                        val fraction = initialSeek!!
                        initialSeek = null
                        player.seekTo((fraction * player.duration).toLong())
                    }
                }
            }
        player?.addListener(listener)
        // A retained player can already be ready before this row attaches its
        // listener; that state will not necessarily emit another transition.
        ready =
            player?.playbackState == Player.STATE_READY ||
                player?.playbackState == Player.STATE_ENDED
        player?.videoSize?.let { size ->
            if (size.width > 0 && size.height > 0)
                onVideoRatio(size.width.toFloat() * size.pixelWidthHeightRatio / size.height)
        }
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE) player?.pause()
        }
        lifecycle.addObserver(observer)
        onDispose {
            lifecycle.removeObserver(observer)
            player?.removeListener(listener)
            playback?.release(owner)
        }
    }
    DisposableEffect(playback, registry, row) {
        registry?.register(owner, row) { playback?.setVisible(owner, false) }
        onDispose { registry?.unregister(owner) }
    }
    SideEffect { playback?.setVisible(owner, mediaVisible && registry?.isVisible(row) != false) }
    if (player == null)
        CircularProgressIndicator(Modifier.align(Alignment.Center).size(24.dp), strokeWidth = 2.dp)
    else
        Box(
            Modifier.fillMaxSize()
                .testTag(if (!fullscreen && !audio && viewed) "inline-player-$id" else "player-$id")
                .semantics {
                    stateDescription = if (ready) ui(R.string.ready) else ui(R.string.loading_state)
                }
        ) {
            if (audio)
                AudioControls(
                    player,
                    title,
                    waveform,
                    id,
                    if (onExpand != null) {
                        {
                            if (onFullscreen != null) onFullscreen(requireNotNull(playback))
                            else onExpand()
                        }
                    } else null,
                )
            else
                AndroidView(
                    factory = { android.widget.FrameLayout(it) },
                    onRelease = { playback?.unbind(it) },
                    update = { host ->
                        playback?.bind(
                            host,
                            fullscreen,
                            if (onFullscreen != null) {
                                { onFullscreen(playback) }
                            } else null,
                            videoScale,
                            videoPan,
                            onControlsVisible,
                        )
                    },
                    modifier = Modifier.fillMaxSize(),
                )
        }
    if (error.isNotBlank())
        Column(
            Modifier.align(Alignment.Center)
                .background(MaterialTheme.colorScheme.surface)
                .padding(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(error, style = MaterialTheme.typography.bodySmall)
            TextButton(
                onClick = {
                    error = ""
                    if (player == null) retry++
                    else {
                        player.prepare()
                        player.play()
                    }
                }
            ) {
                Text(ui(R.string.retry))
            }
        }
}
