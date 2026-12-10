@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.doOnLayout
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.ui.PlayerView
import coil3.request.ImageRequest
import io.github.chriexpe.papo.core.EmbedView
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay

/**
 * One card presentation for received embeds and authoring previews; media sources stay explicit.
 */
@Composable
internal fun EmbedCardLayout(
    e: EmbedView,
    authorImage: @Composable () -> Unit = {},
    media: @Composable () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val uriHandler = LocalUriHandler.current
    val publicUrl = remember(e.url) { e.url.takeIf(::isPublicLink) }
    val accent =
        remember(e.color) {
            runCatching { Color(android.graphics.Color.parseColor(e.color)) }.getOrNull()
        }
    Column(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(MaterialTheme.colorScheme.surface)
            .padding(start = 3.dp)
            .then(if (accent != null) Modifier.background(accent.copy(alpha = .08f)) else Modifier)
    ) {
        if (e.kind != "gif" || e.sourceType == "custom")
            Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                if (e.provider.isNotBlank())
                    Text(
                        e.provider,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                if (e.author.isNotBlank())
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        authorImage()
                        Text(e.author, style = MaterialTheme.typography.labelMedium)
                    }
                if (e.title.isNotBlank() || (e.sourceType == "custom" && publicUrl != null))
                    Text(
                        e.title.ifBlank { e.url },
                        style = MaterialTheme.typography.titleSmall,
                        color = MaterialTheme.colorScheme.primary,
                        modifier =
                            Modifier.then(
                                if (publicUrl != null)
                                    Modifier.clickable {
                                        runCatching { uriHandler.openUri(publicUrl) }
                                    }
                                else Modifier
                            ),
                    )
                if (e.description.isNotBlank())
                    Text(e.description, style = MaterialTheme.typography.bodyMedium)
                if (e.fields.isNotEmpty())
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        e.fields.forEach { field ->
                            Column(
                                if (field.inline) Modifier.widthIn(min = 100.dp, max = 200.dp)
                                else Modifier.fillMaxWidth()
                            ) {
                                Text(field.name, style = MaterialTheme.typography.labelLarge)
                                Text(field.value, style = MaterialTheme.typography.bodyMedium)
                            }
                        }
                    }
            }
        media()
        if (e.footer.isNotBlank())
            Text(
                e.footer,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(14.dp),
            )
        if (e.kind == "gif" && publicUrl != null)
            TextButton(onClick = { runCatching { uriHandler.openUri(publicUrl) } }) {
                Text(e.provider.ifBlank { ui(R.string.open_original) })
            }
    }
}

@Composable
internal fun BoxScope.VideoPreview(
    media: ViewerMedia,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    val viewer = LocalMediaViewer.current
    val active = LocalInlinePlayer.current == media.id
    val frame = LocalMediaFrame.current
    val clip = media.media ?: return
    var ratio by
        remember(media.id, media.width, media.height) {
            mutableStateOf(
                if (media.width > 0 && media.height > 0) media.width.toFloat() / media.height
                else null
            )
        }
    FittedMediaContent(ratio) {
        Box(
            Modifier.fillMaxSize()
                .combinedClickable(
                    onClick = { onPlayer(media.id) },
                    onLongClick = onActions,
                    onLongClickLabel = ui(R.string.message_actions),
                )
        ) {
            PlayableMedia(
                media.id,
                media.title,
                active,
                { onPlayer(media.id) },
                clip,
                poster = media.poster,
                onVideoRatio = {
                    ratio = it
                    frame?.reportVideoRatio(it)
                },
                onFullscreen = { viewer(media.copy(playback = it)) },
            )
        }
    }
}

@Composable
internal fun AudioPreview(
    media: ViewerMedia,
    activePlayer: String?,
    onPlayer: (String?) -> Unit,
    tag: String = "",
) {
    val viewer = LocalMediaViewer.current
    val clip = media.media ?: return
    val waveform by
        produceState(WaveformState(), clip) {
            try {
                value = WaveformState(AudioWaveforms.load(clip))
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                value = WaveformState(failed = true)
            }
        }
    Box(
        Modifier.fillMaxWidth()
            .height(104.dp)
            .testTag(tag)
            .clip(RoundedCornerShape(14.dp))
            .background(MaterialTheme.colorScheme.surfaceContainer)
    ) {
        PlayableMedia(
            media.id,
            media.title,
            activePlayer == media.id,
            { onPlayer(media.id) },
            clip,
            audio = true,
            waveform = waveform,
            onExpand = {
                onPlayer(null)
                viewer(media)
            },
            onFullscreen = { viewer(media.copy(playback = it)) },
        )
    }
}

@Composable
internal fun BoxScope.MediaImage(
    media: SdkMedia?,
    description: String,
    viewer: Boolean = true,
    gif: Boolean = false,
    mime: String = "",
    mediaWidth: Int = 0,
    mediaHeight: Int = 0,
    onActions: (() -> Unit)? = null,
    onFailed: (() -> Unit)? = null,
) {
    val context = LocalContext.current
    var retry by remember { mutableStateOf(0) }
    val openViewer = if (viewer) LocalMediaViewer.current else null
    val shown =
        ViewerMedia(
            media?.identity.orEmpty(),
            description.removePrefix("Photo: "),
            if (gif) "gif" else "image",
            mime,
            mediaWidth,
            mediaHeight,
            media = media,
        )
    var decodeError by remember(media, retry) { mutableStateOf(media == null) }
    var decoded by remember(media, retry) { mutableStateOf(false) }
    var imageRatio by remember(media) { mutableStateOf<Float?>(null) }
    val loader = remember(context) { MediaImages.loader(context) }
    // A new request object asks Coil again after a failure; failures are never cached.
    val request = remember(media, retry) { ImageRequest.Builder(context).data(media).build() }
    if (!decodeError) {
        FittedMediaContent(imageRatio) {
            ManagedAsyncImage(
                request,
                description,
                imageLoader = loader,
                modifier =
                    Modifier.fillMaxSize()
                        .semantics {
                            stateDescription =
                                if (decoded) ui(R.string.loaded) else ui(R.string.loading)
                        }
                        .then(
                            if (viewer)
                                Modifier.combinedClickable(
                                    onClick = { openViewer?.invoke(shown) },
                                    onLongClick = onActions,
                                    onLongClickLabel = ui(R.string.message_actions),
                                )
                            else Modifier
                        ),
                contentScale = ContentScale.Fit,
                onSuccess = {
                    decoded = true
                    val image = it.result.image
                    if (image.width > 0 && image.height > 0)
                        imageRatio = image.width.toFloat() / image.height
                },
                onError = {
                    decodeError = true
                    onFailed?.invoke()
                },
                retentionKey = "image/${media?.identity}",
            )
        }
        if (!decoded)
            CircularProgressIndicator(
                Modifier.align(Alignment.Center).size(24.dp),
                strokeWidth = 2.dp,
            )
    } else
        Column(
            Modifier.align(Alignment.Center).padding(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Icon(Icons.Outlined.BrokenImage, null)
            Text(ui(R.string.image_unavailable), style = MaterialTheme.typography.bodySmall)
            if (media != null) TextButton(onClick = { retry++ }) { Text(ui(R.string.retry)) }
        }
}

@Composable
internal fun BoxScope.PlayButton(title: String, play: () -> Unit) {
    FilledIconButton(onClick = play, modifier = Modifier.align(Alignment.Center).size(56.dp)) {
        Icon(Icons.Outlined.PlayArrow, ui(R.string.play_named, title), Modifier.size(30.dp))
    }
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal class PlaybackHandle(
    val player: ExoPlayer,
    val source: SdkMedia,
    initialPlayIntent: Boolean = true,
    private val save: (PlaybackBookmark) -> Unit = {},
) {
    private val owners = mutableMapOf<Any, Boolean>()
    private var visibilityPaused = true
    private var changingVisibility = false
    private var playIntent = initialPlayIntent
    private val intentListener =
        object : Player.Listener {
            override fun onPlayWhenReadyChanged(ready: Boolean, reason: Int) {
                if (!changingVisibility && !visibilityPaused) playIntent = ready
            }
        }

    init {
        player.addListener(intentListener)
    }

    private var view: PlayerView? = null
    private var controllerVisible = true

    private data class Host(
        val container: android.widget.FrameLayout,
        val fullscreen: Boolean,
        val toggle: (() -> Unit)?,
        val scale: Float,
        val pan: androidx.compose.ui.geometry.Offset,
        val controlsVisible: (Boolean) -> Unit,
    )

    private var inlineHost: Host? = null
    private var fullscreenHost: Host? = null

    fun acquire(owner: Any) {
        owners[owner] = false
        applyVisibility()
    }

    fun setVisible(owner: Any, visible: Boolean) {
        if (owner in owners) {
            owners[owner] = visible
            applyVisibility()
        }
    }

    private fun applyVisibility() {
        val visible = owners.values.any { it }
        if (visible && visibilityPaused) {
            visibilityPaused = false
            changingVisibility = true
            try {
                player.playWhenReady = playIntent
            } finally {
                changingVisibility = false
            }
        } else if (!visible && !visibilityPaused) {
            playIntent = player.playWhenReady
            visibilityPaused = true
            changingVisibility = true
            try {
                player.pause()
            } finally {
                changingVisibility = false
            }
        }
    }

    // Inline, fullscreen and near-viewport retention each hold a lease. Detaching one host must
    // not destroy a player that the shared viewer is still using.
    fun release(owner: Any) {
        if (owners.remove(owner) == null) return
        if (owners.isEmpty()) {
            save(
                PlaybackBookmark(
                    player.currentPosition.coerceAtLeast(0),
                    if (visibilityPaused) playIntent else player.playWhenReady,
                )
            )
            view?.let { native ->
                (native.parent as? android.view.ViewGroup)?.removeView(native)
                native.player = null
            }
            view = null
            inlineHost = null
            fullscreenHost = null
            player.removeListener(intentListener)
            player.release()
        } else applyVisibility()
    }

    fun bind(
        container: android.widget.FrameLayout,
        fullscreen: Boolean,
        toggle: (() -> Unit)?,
        scale: Float,
        pan: androidx.compose.ui.geometry.Offset,
        controlsVisible: (Boolean) -> Unit = {},
    ) {
        val host = Host(container, fullscreen, toggle, scale, pan, controlsVisible)
        if (fullscreen) fullscreenHost = host else inlineHost = host
        if (view == null)
            view =
                (android.view.LayoutInflater.from(container.context)
                        .inflate(R.layout.compose_player, null) as PlayerView)
                    .apply {
                        this.player = this@PlaybackHandle.player
                        setControllerVisibilityListener(
                            PlayerView.ControllerVisibilityListener { visibility ->
                                controllerVisible = visibility == android.view.View.VISIBLE
                                (fullscreenHost ?: inlineHost)
                                    ?.controlsVisible
                                    ?.invoke(controllerVisible)
                            }
                        )
                    }
        attach()
    }

    fun unbind(container: android.widget.FrameLayout) {
        if (inlineHost?.container === container) inlineHost = null
        if (fullscreenHost?.container === container) fullscreenHost = null
        attach()
    }

    private fun attach() {
        val native = view ?: return
        val host = fullscreenHost ?: inlineHost
        if (host == null) {
            (native.parent as? android.view.ViewGroup)?.removeView(native)
            return
        }
        val moved = native.parent !== host.container
        if (moved) {
            (native.parent as? android.view.ViewGroup)?.removeView(native)
            host.container.addView(
                native,
                android.widget.FrameLayout.LayoutParams(
                    android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                    android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                ),
            )
        }
        // Media3 invokes the listener during icon synchronization too. Only
        // changing modes is a user action; initialization must not exit again.
        native.setFullscreenButtonClickListener(
            if (host.toggle != null)
                PlayerView.FullscreenButtonClickListener { requested ->
                    if (requested != host.fullscreen) host.toggle()
                }
            else null
        )
        native.setFullscreenButtonState(host.fullscreen)
        host.controlsVisible(controllerVisible)
        native.videoSurfaceView?.doOnLayout { surface ->
            (surface as? android.view.TextureView)?.setTransform(
                android.graphics.Matrix().apply {
                    postScale(host.scale, host.scale, surface.width / 2f, surface.height / 2f)
                    postTranslate(host.pan.x, host.pan.y)
                }
            )
        }
        if (moved) native.showController()
    }
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
internal fun BoxScope.PlayableMedia(
    id: String,
    title: String,
    active: Boolean,
    activate: () -> Unit,
    media: SdkMedia,
    audio: Boolean = false,
    poster: SdkMedia? = null,
    waveform: WaveformState = WaveformState(),
    onVideoRatio: (Float) -> Unit = {},
    onExpand: (() -> Unit)? = null,
    videoScale: Float = 1f,
    videoPan: androidx.compose.ui.geometry.Offset = androidx.compose.ui.geometry.Offset.Zero,
    handoff: PlaybackHandle? = null,
    fullscreen: Boolean = false,
    onFullscreen: ((PlaybackHandle) -> Unit)? = null,
    onControlsVisible: (Boolean) -> Unit = {},
) {
    val activity = rememberMediaActivity()
    Box(Modifier.fillMaxSize().then(activity.modifier)) {
        PlayableMediaContent(
            id,
            title,
            active && (activity.retained || handoff != null),
            activate,
            media,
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
        )
    }
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
private fun BoxScope.PlayableMediaContent(
    id: String,
    title: String,
    active: Boolean,
    activate: () -> Unit,
    media: SdkMedia,
    audio: Boolean,
    poster: SdkMedia?,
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
) {
    var initialSeek by remember(id) { mutableStateOf<Float?>(null) }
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
            // The server's picture of the clip when it has one, else a frame read from the clip.
            var posterFailed by remember(poster) { mutableStateOf(false) }
            if (poster != null && !posterFailed)
                MediaImage(poster, title, viewer = false, onFailed = { posterFailed = true })
            else VideoPoster(media, title, id)
            PlayButton(title, activate)
        }
        return
    }
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var error by remember(id) { mutableStateOf("") }
    var ready by
        remember(id) {
            mutableStateOf(
                handoff?.player?.playbackState in listOf(Player.STATE_READY, Player.STATE_ENDED)
            )
        }
    var retry by remember(id) { mutableStateOf(0) }
    val registry = LocalMediaVisibilityRegistry.current
    val row = LocalMediaRowId.current
    val retainedPlayback = remember(id, retry) { if (retry == 0) registry?.player(id) else null }
    val existing = handoff ?: retainedPlayback
    val source = existing?.source ?: media
    val bookmarks = LocalPlaybackBookmarks.current
    val playback =
        remember(source, existing) {
            existing
                ?: source.let { request ->
                    val bookmark = bookmarks?.get(id)
                    val factory = SdkMediaDataSource.Factory(request)
                    val player =
                        ExoPlayer.Builder(context)
                            .setMediaSourceFactory(DefaultMediaSourceFactory(factory))
                            .build()
                            .apply {
                                // The address only names the item; every read goes through the SDK.
                                setMediaItem(
                                    MediaItem.fromUri(
                                        "papo-media://item/${request.identity.hashCode()}"
                                    )
                                )
                                bookmark?.let { seekTo(it.position) }
                                playWhenReady = false
                                prepare()
                            }
                    PlaybackHandle(player, request, bookmark?.playWhenVisible ?: true) {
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
                .testTag(
                    if (!fullscreen && !audio && LocalViewedMedia.current?.id == id)
                        "inline-player-$id"
                    else "player-$id"
                )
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

/** Audio has its own controls and never creates a video surface. */
@Composable
private fun AudioControls(
    player: Player,
    title: String,
    waveform: WaveformState,
    id: String,
    onExpand: (() -> Unit)? = null,
) {
    var playing by remember(player) { mutableStateOf(player.isPlaying) }
    var position by remember(player) { mutableLongStateOf(0) }
    var duration by remember(player) { mutableLongStateOf(waveform.data?.durationMs ?: 0) }
    DisposableEffect(player) {
        val listener =
            object : Player.Listener {
                override fun onIsPlayingChanged(isPlaying: Boolean) {
                    playing = isPlaying
                }
            }
        player.addListener(listener)
        onDispose { player.removeListener(listener) }
    }
    LaunchedEffect(player) {
        while (true) {
            position = player.currentPosition.coerceAtLeast(0)
            duration = player.duration.takeIf { it > 0 } ?: waveform.data?.durationMs ?: 0
            delay(250)
        }
    }
    Row(
        Modifier.fillMaxSize()
            .testTag("audio-controls")
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        FilledIconButton(
            onClick = {
                if (player.isPlaying) player.pause()
                else {
                    if (player.playbackState == Player.STATE_ENDED) player.seekTo(0)
                    player.play()
                }
            },
            modifier = Modifier.size(48.dp),
        ) {
            Icon(
                if (playing) Icons.Outlined.Pause else Icons.Outlined.PlayArrow,
                if (playing) "Pause $title" else ui(R.string.play_named, title),
            )
        }
        Column(Modifier.weight(1f)) {
            Text(
                title,
                modifier =
                    Modifier.then(
                        if (onExpand != null)
                            Modifier.clickable(onClickLabel = "Open $title", onClick = onExpand)
                        else Modifier
                    ),
                maxLines = 1,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                style = MaterialTheme.typography.labelMedium,
            )
            AudioWaveformSeek(
                waveform,
                if (duration > 0) position.toFloat() / duration else 0f,
                duration > 0,
                id,
                onSeek = { fraction ->
                    val target = (fraction * duration).toLong()
                    player.seekTo(target)
                    position = target
                },
                modifier = Modifier.fillMaxWidth(),
            )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(audioTime(position), style = MaterialTheme.typography.labelSmall)
                Text(
                    audioTime(duration),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

private fun audioTime(milliseconds: Long): String {
    val seconds = milliseconds.coerceAtLeast(0) / 1000
    return "%d:%02d".format(seconds / 60, seconds % 60)
}

internal fun isPublicLink(raw: String): Boolean = runCatching {
    Uri.parse(raw).let {
        it.scheme in listOf("http", "https") &&
            !it.host.isNullOrBlank() &&
            it.userInfo.isNullOrEmpty()
    }
}
    .getOrDefault(false)
