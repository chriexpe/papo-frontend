@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import android.content.Context
import android.content.Intent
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
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import io.github.chriexpe.papo.core.AttachmentView
import io.github.chriexpe.papo.core.EmbedDetailsView
import io.github.chriexpe.papo.core.EmbedView
import io.github.chriexpe.papo.core.MediaRequest
import io.github.chriexpe.papo.core.MediaResource
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient

/**
 * Shared network pool, never a global authenticated cookie jar. Each request is pinned to its
 * server origin; provider iframes get no Papo headers.
 */
internal object MediaNetwork {
    private val base =
        OkHttpClient.Builder()
            .followRedirects(false)
            .followSslRedirects(false)
            .connectTimeout(5, java.util.concurrent.TimeUnit.SECONDS)
            .readTimeout(10, java.util.concurrent.TimeUnit.SECONDS)
            .build()

    fun client(source: MediaRequest): OkHttpClient =
        base
            .newBuilder()
            .addInterceptor { chain ->
                val request = chain.request()
                val allowed = source.origin.toHttpUrl()
                if (
                    request.url.scheme != allowed.scheme ||
                        request.url.host != allowed.host ||
                        request.url.port != allowed.port
                )
                    throw IOException(ui(R.string.the_media_address_changed))
                val builder = request.newBuilder()
                source.headers.forEach { (key, value) -> builder.header(key, value) }
                chain.proceed(builder.build())
            }
            .build()

    suspend fun download(context: Context, source: MediaRequest, name: String): File =
        withContext(Dispatchers.IO) {
            val directory = File(context.cacheDir, "media-exports").apply { mkdirs() }
            directory
                .listFiles()
                .orEmpty()
                .filter { System.currentTimeMillis() - it.lastModified() > 24 * 60 * 60 * 1000L }
                .forEach { it.delete() }
            val extension =
                name.substringAfterLast('.', "bin").filter(Char::isLetterOrDigit).take(12).ifBlank {
                    "bin"
                }
            val temporary = File.createTempFile("media-", ".$extension", directory)
            try {
                MediaCache.get(context).export(source, temporary)
                temporary
            } catch (e: Exception) {
                temporary.delete()
                throw e
            }
        }
}

@Composable
internal fun MessageMedia(
    message: ChatMessage,
    server: ServerState,
    model: PapoViewModel,
    activePlayer: String?,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
    onEmbedActions: ((EmbedView) -> Unit)? = null,
) {
    GifChoice.marker(message.content)?.let { ProviderGif(server, model, it, onActions) }
    message.attachments.forEach { attachment ->
        Attachment(attachment, server, model, activePlayer, onPlayer, onActions)
    }
    message.visibleEmbeds().forEach { embed ->
        val editCustom = onEmbedActions?.takeIf { embed.sourceType == "custom" }
        val actions = if (editCustom == null) onActions else ({ editCustom(embed) })
        EmbedCard(
            embed,
            server,
            model,
            activePlayer,
            onPlayer,
            actions,
            contextualActions = editCustom != null,
            sourceUrl = embedSourceUrl(message, embed),
        )
    }
    message
        .nativeLinks()
        .distinctBy { it.url }
        .filter { link -> message.embeds.none { it.url == link.url } }
        .forEach { link ->
            val kind = directMediaKind(link.url) ?: return@forEach
            val title =
                Uri.parse(link.url).lastPathSegment?.takeIf { it.isNotBlank() } ?: uiLabel("Media")
            val gif =
                if (kind == "gif") GifChoice("url:${link.url}", title, url = link.url) else null
            val media =
                ViewerMedia(
                    "${server.url}/${server.me}/url/${link.url}",
                    title,
                    kind,
                    gif = gif,
                    url = link.url,
                )
            if (kind == "audio") {
                AudioPreview(server, model, media, activePlayer, onPlayer)
            } else
                ReservedMedia(0, 0, tag = "direct-media-${message.id}") {
                    if (kind == "video")
                        VideoPreview(
                            server,
                            model,
                            media,
                            onPlayer = onPlayer,
                            onActions = onActions,
                        )
                    else
                        MediaImage(
                            server,
                            model,
                            title,
                            publicUrl = link.url,
                            gif = gif,
                            onActions = onActions,
                        )
                }
        }
}

@Composable
private fun Attachment(
    a: AttachmentView,
    server: ServerState,
    model: PapoViewModel,
    activePlayer: String?,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    var revealed by rememberSaveable(server.url, server.me, a.id) { mutableStateOf(false) }
    val blocked = a.status == "blocked"
    val sensitive = (a.status == "sensitive" || a.spoiler) && !revealed
    if (blocked || sensitive) {
        // Keep the reveal/error controls usable even when the hidden artwork is very thin.
        ReservedMedia(
            0,
            0,
            tag = "attachment-${a.id}",
            background = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            Column(
                Modifier.align(Alignment.Center).padding(20.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(if (sensitive) Icons.Outlined.VisibilityOff else Icons.Outlined.Shield, null)
                Text(
                    if (blocked) ui(R.string.media_unavailable)
                    else if (a.spoiler) ui(R.string.attachment_spoiler)
                    else ui(R.string.sensitive_media),
                    modifier = Modifier.padding(top = 8.dp),
                )
                if (sensitive)
                    TextButton(onClick = { revealed = true }) { Text(ui(R.string.show_media)) }
            }
        }
        return
    }
    when (a.kind) {
        "image" ->
            ReservedMedia(a.width, a.height, fallback = 4f / 3f, tag = "attachment-${a.id}") {
                MediaImage(
                    server,
                    model,
                    "Photo: ${a.name}",
                    resource = MediaResource.Attachment(a.id, false),
                    mediaWidth = a.width,
                    mediaHeight = a.height,
                    gif =
                        if (
                            a.mime.substringBefore(';').equals("image/gif", true) ||
                                a.name.endsWith(".gif", true)
                        )
                            GifChoice(
                                "attachment:${a.id}",
                                a.name,
                                attachment = a.id,
                                width = a.width,
                                height = a.height,
                            )
                        else null,
                    onActions = onActions,
                )
            }
        "video",
        "audio" -> {
            val id = "${server.url}/${server.me}/attachment/${a.id}"
            val media =
                ViewerMedia(
                    id,
                    a.name,
                    a.kind,
                    a.mime,
                    a.width,
                    a.height,
                    resource = MediaResource.Attachment(a.id, false),
                )
            if (a.kind == "audio") {
                AudioPreview(
                    server,
                    model,
                    media,
                    activePlayer,
                    onPlayer,
                    tag = "audio-attachment-${a.id}",
                )
            } else
                ReservedMedia(a.width, a.height, tag = "attachment-${a.id}") {
                    VideoPreview(
                        server,
                        model,
                        media,
                        poster = if (a.thumbnail) MediaResource.Attachment(a.id, true) else null,
                        onPlayer = onPlayer,
                        onActions = onActions,
                    )
                }
        }
        else -> FileAttachment(a, server, model)
    }
}

@Composable
private fun FileAttachment(a: AttachmentView, server: ServerState, model: PapoViewModel) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    Column(
        Modifier.fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .padding(12.dp)
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.InsertDriveFile, null, Modifier.padding(end = 12.dp))
            Column(Modifier.weight(1f)) {
                Text(a.name, style = MaterialTheme.typography.bodyMedium)
                Text(
                    if (a.sizeBytes > 1024 * 1024) "${a.sizeBytes / (1024 * 1024)} MB"
                    else "${a.sizeBytes / 1024} KB",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (loading) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
            else
                IconButton(
                    onClick = {
                        loading = true
                        error = ""
                        scope.launch {
                            try {
                                val request =
                                    model.mediaRequest(
                                        server.url,
                                        MediaResource.Attachment(a.id, false),
                                    )
                                val file = MediaNetwork.download(context, request, a.name)
                                val uri =
                                    FileProvider.getUriForFile(
                                        context,
                                        "${context.packageName}.files",
                                        file,
                                        a.name,
                                    )
                                val intent =
                                    Intent(Intent.ACTION_VIEW)
                                        .setDataAndType(uri, a.mime)
                                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                                context.startActivity(
                                    Intent.createChooser(intent, ui(R.string.open_named, a.name))
                                )
                            } catch (e: CancellationException) {
                                throw e
                            } catch (e: Exception) {
                                error = ui(R.string.couldn_t_open_this_file_try_again)
                            } finally {
                                loading = false
                            }
                        }
                    }
                ) {
                    Icon(Icons.Outlined.OpenInNew, ui(R.string.open_named, a.name))
                }
        }
        if (error.isNotBlank())
            Text(
                error,
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
    }
}

@Composable
private fun EmbedCard(
    e: EmbedView,
    server: ServerState,
    model: PapoViewModel,
    activePlayer: String?,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
    contextualActions: Boolean = false,
    sourceUrl: String = e.url,
) {
    if (e.nativeMedia) {
        ReservedMedia(
            e.width,
            e.height,
            fallback = if (e.kind == "video") 16f / 9f else 4f / 3f,
            tag = "embed-${e.id}",
        ) {
            EmbedVisual(e, server, model, onPlayer, onActions)
        }
        return
    }
    if (e.sourceType != "custom" && e.kind != "gif") {
        val activity = rememberMediaActivity()
        val details =
            rememberEmbedDetails(
                e,
                server,
                model,
                sourceUrl,
                activity.retained && e.kind != "iframe",
            )
        Box(Modifier.fillMaxWidth().then(activity.modifier)) {
            SocialEmbedCard(e, server, model, details) {
                when (e.kind) {
                    "image",
                    "video" ->
                        ReservedMedia(
                            e.width,
                            e.height,
                            tag = "embed-${e.id}",
                            heightLimit = null,
                        ) {
                            EmbedVisual(e, server, model, onPlayer, onActions, details, sourceUrl)
                        }
                    "iframe" ->
                        ReservedMedia(e.width, e.height, tag = "embed-${e.id}") {
                            val id = "${server.url}/${server.me}/iframe/${e.id}"
                            if (activePlayer == id) ProviderPlayer(e.iframeUrl, onPlayer)
                            else {
                                if (e.hasImage)
                                    MediaImage(server, model, e.title, embed = e, viewer = false)
                                PlayButton(e.title.ifBlank { ui(R.string.youtube_video) }) {
                                    onPlayer(id)
                                }
                            }
                        }
                }
            }
        }
        return
    }
    EmbedCardLayout(
        e,
        modifier =
            if (contextualActions)
                Modifier.testTag("custom-embed-${e.id}")
                    .combinedClickable(onClick = {}, onLongClick = onActions)
            else Modifier,
        authorImage = {
            if (e.hasAuthorImage)
                Box(Modifier.size(24.dp).clip(RoundedCornerShape(12.dp))) {
                    MediaImage(
                        server,
                        model,
                        "${e.author} avatar",
                        embed = e,
                        author = true,
                        viewer = false,
                    )
                }
        },
        media = {
            when (e.kind) {
                "image",
                "gif" ->
                    ReservedMedia(e.width, e.height, fallback = 4f / 3f, tag = "embed-${e.id}") {
                        EmbedVisual(e, server, model, onPlayer, onActions)
                    }
                "video" ->
                    ReservedMedia(e.width, e.height, tag = "embed-${e.id}") {
                        EmbedVisual(e, server, model, onPlayer, onActions)
                    }
                "iframe" ->
                    ReservedMedia(e.width, e.height, tag = "embed-${e.id}") {
                        val id = "${server.url}/${server.me}/iframe/${e.id}"
                        if (activePlayer == id) ProviderPlayer(e.iframeUrl, onPlayer)
                        else {
                            if (e.hasImage)
                                MediaImage(server, model, e.title, embed = e, viewer = false)
                            PlayButton(e.title.ifBlank { ui(R.string.youtube_video) }) {
                                onPlayer(id)
                            }
                        }
                    }
            }
        },
    )
}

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
private fun BoxScope.EmbedVisual(
    e: EmbedView,
    server: ServerState,
    model: PapoViewModel,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
    details: EmbedDetailsView? = null,
    sourceUrl: String = e.url,
) {
    if (e.kind == "video")
        VideoPreview(
            server,
            model,
            ViewerMedia(
                "${server.url}/${server.me}/embed/${e.id}",
                e.title.ifBlank { uiLabel("Video") },
                "video",
                e.mime,
                e.width,
                e.height,
                resource = MediaResource.EmbedVideo(e.id),
                embed = e,
                details = details,
                embedSource = sourceUrl,
            ),
            embedPoster = e.takeIf { it.hasImage || it.sourceType != "custom" },
            onPlayer = onPlayer,
            onActions = onActions,
        )
    else
        MediaImage(
            server,
            model,
            e.title.ifBlank { ui(R.string.image_preview) },
            embed = e,
            gif =
                if (e.kind == "gif")
                    GifChoice(
                        "embed:${e.id}",
                        e.title.ifBlank { "GIF" },
                        url = e.url,
                        embed = e.id,
                        revision = e.revision,
                        width = e.width,
                        height = e.height,
                    )
                else null,
            onActions = onActions,
        )
}

@Composable
internal fun BoxScope.VideoPreview(
    server: ServerState,
    model: PapoViewModel,
    media: ViewerMedia,
    poster: MediaResource? = null,
    embedPoster: EmbedView? = null,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    val viewer = LocalMediaViewer.current
    val active = LocalInlinePlayer.current == media.id
    val frame = LocalMediaFrame.current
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
                server,
                model,
                media.id,
                media.title,
                active,
                { onPlayer(media.id) },
                media.resource,
                poster = poster,
                embedPoster = embedPoster,
                publicUrl = media.url,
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
private fun AudioPreview(
    server: ServerState,
    model: PapoViewModel,
    media: ViewerMedia,
    activePlayer: String?,
    onPlayer: (String?) -> Unit,
    tag: String = "",
) {
    val viewer = LocalMediaViewer.current
    val waveform by
        produceState(WaveformState(), server.url, server.me, media.id) {
            try {
                value =
                    WaveformState(
                        if (media.resource != null) model.audioWaveform(server, media.resource)
                        else model.publicAudioWaveform(server, media.url)
                    )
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
            server,
            model,
            media.id,
            media.title,
            activePlayer == media.id,
            { onPlayer(media.id) },
            media.resource,
            audio = true,
            waveform = waveform,
            publicUrl = media.url,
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
    server: ServerState,
    model: PapoViewModel,
    description: String,
    resource: MediaResource? = null,
    embed: EmbedView? = null,
    author: Boolean = false,
    viewer: Boolean = true,
    gif: GifChoice? = null,
    publicUrl: String = "",
    mediaWidth: Int = embed?.width ?: 0,
    mediaHeight: Int = embed?.height ?: 0,
    onActions: (() -> Unit)? = null,
) {
    val context = LocalContext.current
    val openViewer = if (viewer) LocalMediaViewer.current else null
    val media =
        ViewerMedia(
            "${server.url}/${server.me}/image/${embed?.id ?: resource ?: publicUrl}",
            description.removePrefix("Photo: "),
            if (gif != null) "gif" else "image",
            embed?.mime.orEmpty(),
            mediaWidth,
            mediaHeight,
            resource,
            embed,
            gif,
            publicUrl,
        )
    // Temporary presentation adapter for the remaining legacy message/viewer routes.
    // Its final callers are replaced by the SdkMediaInput overload before entry activation.
    val sourceKey =
        listOf(server.url, server.me, resource, embed?.id, embed?.revision, author, publicUrl)
    NativeMediaImage(
        sourceKey = sourceKey,
        description = description,
        load = {
            kotlinx.coroutines.flow.flow {
                if (embed != null) emit(model.embedImage(server, embed.id, embed.revision, author))
                else {
                    val source =
                        if (publicUrl.isNotBlank()) model.publicMediaRequest(server, publicUrl)
                        else model.mediaRequest(server.url, requireNotNull(resource))
                    MediaCache.get(context).images(source).collect { emit(it) }
                }
            }
        },
        onClick = if (viewer) ({ openViewer?.invoke(media) }) else null,
        onActions = onActions,
    )
    if (gif != null) GifStar(server, model, gif, Modifier.align(Alignment.TopEnd))
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
internal fun BoxScope.PlayableMedia(
    server: ServerState,
    model: PapoViewModel,
    id: String,
    title: String,
    active: Boolean,
    activate: () -> Unit,
    resource: MediaResource?,
    audio: Boolean = false,
    poster: MediaResource? = null,
    embedPoster: EmbedView? = null,
    waveform: WaveformState = WaveformState(),
    publicUrl: String = "",
    onVideoRatio: (Float) -> Unit = {},
    onExpand: (() -> Unit)? = null,
    videoScale: Float = 1f,
    videoPan: androidx.compose.ui.geometry.Offset = androidx.compose.ui.geometry.Offset.Zero,
    handoff: PlaybackHandle? = null,
    fullscreen: Boolean = false,
    onFullscreen: ((PlaybackHandle) -> Unit)? = null,
    onControlsVisible: (Boolean) -> Unit = {},
) {
    val context = LocalContext.current
    // This wrapper is only for the old MessageMedia/MediaViewer callers. Delete it with their
    // final SDK caller migration; the shared native player never dispatches to a legacy runtime.
    val sourceKey = listOf(server.url, server.me, resource, publicUrl)
    NativePlayableMedia(
        sourceKey = sourceKey,
        openSource = {
            val source =
                if (publicUrl.isNotBlank()) model.publicMediaRequest(server, publicUrl)
                else model.mediaRequest(server.url, requireNotNull(resource))
            NativePlaybackSource(Uri.parse(source.url), MediaCache.get(context).factory(source))
        },
        id = id,
        title = title,
        active = active,
        activate = activate,
        audio = audio,
        poster = {
            if (embedPoster != null && embedPoster.sourceType != "custom")
                VideoPoster(server, model, resource, publicUrl, embedPoster)
            else if (poster != null || embedPoster != null)
                MediaImage(
                    server,
                    model,
                    title,
                    resource = poster,
                    embed = embedPoster,
                    viewer = false,
                )
        },
        waveform = waveform,
        onVideoRatio = onVideoRatio,
        onExpand = onExpand,
        videoScale = videoScale,
        videoPan = videoPan,
        handoff = handoff,
        fullscreen = fullscreen,
        onFullscreen = onFullscreen,
        onControlsVisible = onControlsVisible,
        viewed = LocalViewedMedia.current?.id == id,
    )
}

internal fun isPublicLink(raw: String): Boolean = runCatching {
    Uri.parse(raw).let {
        it.scheme in listOf("http", "https") &&
            !it.host.isNullOrBlank() &&
            it.userInfo.isNullOrEmpty()
    }
}
    .getOrDefault(false)
