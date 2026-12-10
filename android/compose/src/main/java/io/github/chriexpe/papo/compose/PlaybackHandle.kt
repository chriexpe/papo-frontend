package io.github.chriexpe.papo.compose

import android.net.Uri
import androidx.core.view.doOnLayout
import androidx.media3.common.Player
import androidx.media3.datasource.DataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.PlayerView

/** Native player inputs; the factory retains the exact source's own SDK admission capability. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal class NativePlaybackSource(
    val uri: Uri,
    val factory: DataSource.Factory,
    private val onRelease: () -> Unit = {},
) {
    private val owners = mutableSetOf<Any>()
    private var closed = false

    fun acquire(owner: Any) {
        check(!closed) { "Native playback source is closed" }
        owners.add(owner)
    }

    fun release(owner: Any) {
        if (!owners.remove(owner) || owners.isNotEmpty()) return
        closed = true
        onRelease()
    }
}

/** One native player shared by inline/fullscreen presentation; it owns no account or transport. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal class PlaybackHandle(
    val player: ExoPlayer,
    val source: NativePlaybackSource,
    initialPlayIntent: Boolean = true,
    val sourceKey: Any = source,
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
        source.acquire(this)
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
            try {
                player.release()
            } finally {
                source.release(this)
            }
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
