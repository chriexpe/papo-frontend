package io.github.chriexpe.papo.compose

import android.content.Context
import android.graphics.BitmapFactory
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.platform.LocalContext
import io.github.chriexpe.papo.core.EmbedDetailsView
import io.github.chriexpe.papo.core.EmbedView
import io.github.chriexpe.papo.core.MediaResource
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal data class ViewerMedia(
    val id: String,
    val title: String,
    val kind: String,
    val mime: String = "",
    val width: Int = 0,
    val height: Int = 0,
    val resource: MediaResource? = null,
    val embed: EmbedView? = null,
    val gif: GifChoice? = null,
    val url: String = "",
    val playback: PlaybackHandle? = null,
    val details: EmbedDetailsView? = null,
    val embedSource: String = "",
)

internal val LocalMediaViewer =
    staticCompositionLocalOf<(ViewerMedia) -> Unit> { error(ui(R.string.missing_media_viewer)) }
internal val LocalViewedMedia = compositionLocalOf<ViewerMedia?> { null }
internal val LocalInlinePlayer = compositionLocalOf<String?> { null }

// Temporary old-route presentation adapter. Delete at E10 after every route passes SDK sources.
@Composable
internal fun MediaViewer(
    server: ServerState,
    model: PapoViewModel,
    media: ViewerMedia,
    onClose: () -> Unit,
) {
    val context = LocalContext.current
    var visible by remember(media.id) { mutableStateOf(true) }
    val resolvedDetails =
        media.embed
            ?.takeIf { media.kind == "video" && it.sourceType != "custom" }
            ?.let {
                rememberEmbedDetails(it, server, model, media.embedSource.ifBlank { it.url }, true)
            } ?: media.details
    NativeMediaViewer(
        id = media.id,
        title = media.title,
        kind = media.kind,
        initialWidth = media.width,
        initialHeight = media.height,
        onClose = onClose,
        save = { downloadViewerMedia(context, server, model, media) },
        hideTitle = media.kind == "video" && media.embed != null,
        actions = { media.gif?.let { GifStar(server, model, it, light = true) } },
    ) { scale, bounded, onRatio, onControlsVisible ->
        if (media.kind in listOf("video", "audio")) {
            val waveform by
                produceState(WaveformState(), media.id) {
                    if (media.kind == "audio")
                        try {
                            value =
                                WaveformState(
                                    if (media.resource != null)
                                        model.audioWaveform(
                                            server,
                                            media.resource,
                                        )
                                    else
                                        model.publicAudioWaveform(
                                            server,
                                            media.url,
                                        )
                                )
                        } catch (e: CancellationException) {
                            throw e
                        } catch (_: Exception) {
                            value = WaveformState(failed = true)
                        }
                }
            PlayableMedia(
                server,
                model,
                media.id,
                media.title,
                true,
                {},
                media.resource,
                audio = media.kind == "audio",
                waveform = waveform,
                publicUrl = media.url,
                onVideoRatio = onRatio,
                videoScale = scale,
                videoPan = bounded,
                handoff = media.playback,
                fullscreen = true,
                onFullscreen = { onClose() },
                onControlsVisible = {
                    visible = it
                    onControlsVisible(it)
                },
            )
            if (media.kind == "video" && visible)
                media.embed?.let {
                    EmbedVideoOverlay(it, server, model, resolvedDetails)
                }
        } else ViewerImage(server, model, media, onRatio = onRatio)
    }
}

@Composable
private fun BoxScope.ViewerImage(
    server: ServerState,
    model: PapoViewModel,
    media: ViewerMedia,
    onRatio: (Float) -> Unit,
) {
    val context = LocalContext.current
    NativeViewerImage(
        media.id,
        media.title,
        load = {
            kotlinx.coroutines.flow.flow {
                val gif = media.gif
                when {
                    gif != null &&
                        model.expressions.file(model.expressions.owner(server), gif.key).isFile ->
                        emit(model.expressions.file(model.expressions.owner(server), gif.key))
                    media.embed != null ->
                        emit(model.embedImage(server, media.embed.id, media.embed.revision))
                    gif?.embed?.isNotBlank() == true ->
                        emit(model.embedImage(server, gif.embed, gif.revision))
                    else -> {
                        val source =
                            when {
                                gif?.attachment?.isNotBlank() == true ->
                                    model.mediaRequest(
                                        server.url,
                                        MediaResource.Attachment(gif.attachment, false),
                                    )
                                gif != null ->
                                    model.publicMediaRequest(
                                        server,
                                        (if (gif.url.isBlank() && gif.providerId.isNotBlank())
                                                model.gifItem(server, gif.providerId)
                                            else gif)
                                            .url,
                                        gif = true,
                                    )
                                media.url.isNotBlank() ->
                                    model.publicMediaRequest(server, media.url)
                                else ->
                                    model.mediaRequest(server.url, requireNotNull(media.resource))
                            }
                        MediaCache.get(context).images(source).collect { emit(it) }
                    }
                }
            }
        },
        onRatio,
    )
}

private suspend fun downloadViewerMedia(
    context: Context,
    server: ServerState,
    model: PapoViewModel,
    media: ViewerMedia,
) {
    var temporary: File? = null
    try {
        val file =
            when {
                media.gif != null &&
                    model.expressions.file(model.expressions.owner(server), media.gif.key).isFile ->
                    model.expressions.file(model.expressions.owner(server), media.gif.key)
                media.gif?.embed?.isNotBlank() == true ->
                    withContext(Dispatchers.IO) {
                        File.createTempFile("download-image-", ".bin", context.cacheDir).also {
                            temporary = it
                            it.writeBytes(
                                model.embedImage(server, media.gif.embed, media.gif.revision)
                            )
                        }
                    }
                media.gif != null -> {
                    val gif = media.gif
                    val source =
                        if (gif.attachment.isNotBlank())
                            model.mediaRequest(
                                server.url,
                                MediaResource.Attachment(gif.attachment, false),
                            )
                        else
                            model.publicMediaRequest(
                                server,
                                (if (gif.url.isBlank() && gif.providerId.isNotBlank())
                                        model.gifItem(server, gif.providerId)
                                    else gif)
                                    .url,
                                gif = true,
                            )
                    MediaNetwork.download(context, source, media.title).also { temporary = it }
                }
                media.embed != null && media.kind in listOf("image", "gif") ->
                    withContext(Dispatchers.IO) {
                        val bytes = model.embedImage(server, media.embed.id, media.embed.revision)
                        File.createTempFile("download-image-", ".bin", context.cacheDir).also {
                            temporary = it
                            it.writeBytes(bytes)
                        }
                    }
                else -> {
                    val source =
                        if (media.url.isNotBlank()) model.publicMediaRequest(server, media.url)
                        else model.mediaRequest(server.url, requireNotNull(media.resource))
                    MediaNetwork.download(context, source, media.title).also { temporary = it }
                }
            }
        val imageMime =
            if (media.kind in listOf("image", "gif"))
                withContext(Dispatchers.IO) {
                    BitmapFactory.Options()
                        .apply {
                            inJustDecodeBounds = true
                            BitmapFactory.decodeFile(file.absolutePath, this)
                        }
                        .outMimeType
                }
            else null
        val mime = mediaDownloadMime(media.kind, media.mime, imageMime)
        val name = mediaDownloadName(media.title, mime)
        saveMediaDownload(context, file, name, mime)
    } finally {
        temporary?.delete()
    }
}
