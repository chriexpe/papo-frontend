package io.github.chriexpe.papo.compose

import android.graphics.BitmapFactory
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.RowScope
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Source capability and display fields remain separate throughout fullscreen handoff and save. */
@Composable
internal fun MediaViewer(
    input: SdkMediaInput,
    id: String,
    title: String,
    kind: String,
    onClose: () -> Unit,
    mime: String = "",
    width: Int = 0,
    height: Int = 0,
    poster: SdkMediaInput? = null,
    playback: PlaybackHandle? = null,
    hideTitle: Boolean = false,
    actions: @Composable RowScope.() -> Unit = {},
    overlay: @Composable BoxScope.() -> Unit = {},
) {
    val context = LocalContext.current
    var controlsVisible by remember(input, id) { mutableStateOf(true) }
    NativeMediaViewer(
        id = id,
        title = title,
        kind = kind,
        initialWidth = width,
        initialHeight = height,
        onClose = onClose,
        hideTitle = hideTitle,
        actions = actions,
        save = {
            val imageMime =
                if (kind in listOf("image", "gif"))
                    withContext(Dispatchers.IO) {
                        sdkMediaStream(input).use { source ->
                            BitmapFactory.Options()
                                .apply {
                                    inJustDecodeBounds = true
                                    BitmapFactory.decodeStream(source, null, this)
                                }
                                .outMimeType
                        }
                    }
                else null
            val resolvedMime = mediaDownloadMime(kind, mime, imageMime)
            saveSdkMediaDownload(
                context,
                input,
                mediaDownloadName(title, resolvedMime),
                resolvedMime,
            )
        },
    ) { scale, pan, onRatio, onControlsVisible ->
        if (kind in listOf("video", "audio")) {
            val waveform by
                produceState(WaveformState(), input, kind) {
                    if (kind == "audio")
                        try {
                            value = WaveformState(AudioWaveformDecoder.decode(input))
                        } catch (failure: CancellationException) {
                            throw failure
                        } catch (_: Exception) {
                            value = WaveformState(failed = true)
                        }
                }
            PlayableMedia(
                input = input,
                id = id,
                title = title,
                active = true,
                activate = {},
                audio = kind == "audio",
                poster = poster,
                waveform = waveform,
                onVideoRatio = onRatio,
                videoScale = scale,
                videoPan = pan,
                handoff = playback,
                fullscreen = true,
                onFullscreen = { onClose() },
                onControlsVisible = {
                    controlsVisible = it
                    onControlsVisible(it)
                },
            )
            if (kind == "video" && controlsVisible) overlay()
        } else NativeViewerImage(input, title, { sdkImageDeliveries(input) }, onRatio)
    }
}
