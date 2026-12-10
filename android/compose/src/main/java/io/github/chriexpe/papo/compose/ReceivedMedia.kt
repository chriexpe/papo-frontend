package io.github.chriexpe.papo.compose

import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.outlined.InsertDriveFile
import androidx.compose.material.icons.outlined.OpenInNew
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import com.papo.sdk.generated.FfiAttachment
import com.papo.sdk.generated.FfiAttachmentKind
import com.papo.sdk.generated.FfiCardPicture
import com.papo.sdk.generated.FfiCardVideo
import com.papo.sdk.generated.FfiLinkCardView
import com.papo.sdk.generated.FfiLinkPreview
import com.papo.sdk.generated.FfiMediaSize
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiModeration
import com.papo.sdk.generated.FfiProviderPlayer
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.launch

/**
 * A message's received media in the established order: its attachments, then the SDK's link
 * previews (a picture or clip alone, or a card). Every picture, clip and file is read through the
 * SDK; the only address a card opens is the page's.
 */
@Composable
internal fun MessageMedia(
    message: MessageItem,
    activePlayer: String?,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    val scope = LocalAccountScope.current ?: return
    val source = message.message ?: return
    val view = remember(source) { source.snapshot() }
    val previews =
        remember(source) { runCatching { source.linkPreviews() }.getOrDefault(emptyList()) }
    // Cards a webhook or bot wrote keep the plain card; fetched link cards use the social card.
    val custom =
        remember(view) {
            view.embeds.orEmpty().filter { it.sourceType == "custom" }.mapNotNull { it.id }.toSet()
        }
    view.attachments.orEmpty().forEach { attachment ->
        ReceivedAttachment(scope, attachment, activePlayer, onPlayer, onActions)
    }
    previews.forEach { preview ->
        when (preview) {
            is FfiLinkPreview.Media ->
                PreviewPicture(
                    scope,
                    preview.embedId,
                    preview.title.orEmpty(),
                    preview.picture,
                    onPlayer,
                    onActions,
                )
            is FfiLinkPreview.Card -> {
                val card = remember(preview) { preview.card.snapshot() }
                LinkCard(scope, card, card.embedId in custom, activePlayer, onPlayer, onActions)
            }
        }
    }
}

private fun FfiMediaSize.pixels(): Pair<Int, Int> =
    when (this) {
        is FfiMediaSize.Exact -> widthPx.toInt() to heightPx.toInt()
        else -> 0 to 0
    }

private fun FfiAttachment.pixels(): Pair<Int, Int> =
    mediaSize.pixels().takeIf { it.first > 0 } ?: ((width ?: 0L).toInt() to (height ?: 0L).toInt())

@Composable
private fun ReceivedAttachment(
    scope: AccountScope,
    attachment: FfiAttachment,
    activePlayer: String?,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    val id = attachment.id ?: return
    val name = attachment.originalFileName.orEmpty()
    val mime = attachment.mimeType.orEmpty()
    val (width, height) = attachment.pixels()
    var revealed by
        rememberSaveable(scope.account.serverId, scope.account.userId, id) {
            mutableStateOf(false)
        }
    val blocked = attachment.moderation == FfiModeration.BLOCKED
    val hidden = attachment.hiddenUntilRevealed && !revealed
    if (blocked || hidden) {
        // Keep the reveal/error controls usable even when the hidden artwork is very thin.
        ReservedMedia(
            0,
            0,
            tag = "attachment-$id",
            background = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            Column(
                Modifier.align(Alignment.Center).padding(20.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(if (hidden) Icons.Outlined.VisibilityOff else Icons.Outlined.Shield, null)
                Text(
                    if (blocked) ui(R.string.media_unavailable)
                    else if (attachment.spoiler == true) ui(R.string.attachment_spoiler)
                    else ui(R.string.sensitive_media),
                    modifier = Modifier.padding(top = 8.dp),
                )
                if (hidden && !blocked)
                    TextButton(onClick = { revealed = true }) { Text(ui(R.string.show_media)) }
            }
        }
        return
    }
    val media = scope.media(FfiMediaSource.Attachment(id))
    when (attachment.kind) {
        FfiAttachmentKind.IMAGE,
        FfiAttachmentKind.GIF ->
            ReservedMedia(width, height, fallback = 4f / 3f, tag = "attachment-$id") {
                MediaImage(
                    media,
                    "Photo: $name",
                    gif = attachment.kind == FfiAttachmentKind.GIF,
                    mime = mime,
                    mediaWidth = width,
                    mediaHeight = height,
                    onActions = onActions,
                )
            }
        FfiAttachmentKind.VIDEO -> {
            val shown =
                ViewerMedia(
                    media.identity,
                    name,
                    "video",
                    mime,
                    width,
                    height,
                    media = media,
                    poster =
                        attachment.thumbnailId?.let {
                            scope.media(FfiMediaSource.Thumbnail(id))
                        },
                )
            ReservedMedia(width, height, tag = "attachment-$id") {
                VideoPreview(shown, onPlayer = onPlayer, onActions = onActions)
            }
        }
        FfiAttachmentKind.AUDIO ->
            AudioPreview(
                ViewerMedia(media.identity, name, "audio", mime, media = media),
                activePlayer,
                onPlayer,
                tag = "audio-attachment-$id",
            )
        FfiAttachmentKind.FILE -> FileAttachment(media, name, mime, attachment.sizeBytes ?: 0L)
    }
}

/** A file card: Open hands the file to another app through a short-lived export. */
@Composable
private fun FileAttachment(media: SdkMedia, name: String, mime: String, sizeBytes: Long) {
    val context = LocalContext.current
    val coroutines = rememberCoroutineScope()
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
                Text(name, style = MaterialTheme.typography.bodyMedium)
                Text(
                    if (sizeBytes > 1024 * 1024) "${sizeBytes / (1024 * 1024)} MB"
                    else "${sizeBytes / 1024} KB",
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
                        coroutines.launch {
                            try {
                                val file = media.export(context, name)
                                val uri =
                                    FileProvider.getUriForFile(
                                        context,
                                        "${context.packageName}.files",
                                        file,
                                        name,
                                    )
                                val intent =
                                    Intent(Intent.ACTION_VIEW)
                                        .setDataAndType(uri, mime)
                                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                                context.startActivity(
                                    Intent.createChooser(intent, ui(R.string.open_named, name))
                                )
                            } catch (e: CancellationException) {
                                throw e
                            } catch (_: Exception) {
                                error = ui(R.string.couldn_t_open_this_file_try_again)
                            } finally {
                                loading = false
                            }
                        }
                    }
                ) {
                    Icon(Icons.Outlined.OpenInNew, ui(R.string.open_named, name))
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

/** A link preview that is only a picture or a clip (a GIF link, an image link). */
@Composable
private fun PreviewPicture(
    scope: AccountScope,
    embedId: String,
    title: String,
    picture: FfiCardPicture,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    val (width, height) = picture.size.pixels()
    ReservedMedia(width, height, fallback = 4f / 3f, tag = "embed-$embedId") {
        CardVisual(scope, title, picture, onPlayer, onActions)
    }
}

@Composable
private fun BoxScope.CardVisual(
    scope: AccountScope,
    title: String,
    picture: FfiCardPicture,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    val media = scope.media(picture.source)
    val (width, height) = picture.size.pixels()
    if (picture.kind == FfiAttachmentKind.VIDEO)
        VideoPreview(
            ViewerMedia(
                media.identity,
                title.ifBlank { uiLabel("Video") },
                "video",
                picture.mime.orEmpty(),
                width,
                height,
                media = media,
            ),
            onPlayer = onPlayer,
            onActions = onActions,
        )
    else
        MediaImage(
            media,
            title.ifBlank { ui(R.string.image_preview) },
            gif = picture.kind == FfiAttachmentKind.GIF,
            mime = picture.mime.orEmpty(),
            mediaWidth = width,
            mediaHeight = height,
            onActions = onActions,
        )
}

/** A card's clip: the server's relay of the video, or a provider's player behind a play button. */
@Composable
private fun CardMedia(
    scope: AccountScope,
    card: FfiLinkCardView,
    activePlayer: String?,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    val title = card.title.orEmpty()
    val picture = card.picture
    val provider: FfiProviderPlayer? = (card.video as? FfiCardVideo.Provider)?.player ?: card.track
    when (val video = card.video) {
        is FfiCardVideo.Clip -> {
            val (width, height) = video.size.pixels()
            val media = scope.media(video.source)
            ReservedMedia(width, height, tag = "embed-${card.embedId}", heightLimit = null) {
                VideoPreview(
                    ViewerMedia(
                        media.identity,
                        title.ifBlank { uiLabel("Video") },
                        "video",
                        video.mime,
                        width,
                        height,
                        media = media,
                        poster = picture?.let { scope.media(it.source) },
                    ),
                    onPlayer = onPlayer,
                    onActions = onActions,
                )
            }
            return
        }
        else -> {}
    }
    if (provider != null) {
        val (width, height) = picture?.size?.pixels() ?: (0 to 0)
        val id = "${scope.account.serverId}/${scope.account.userId}/player/${card.embedId}"
        ReservedMedia(width, height, tag = "embed-${card.embedId}") {
            if (activePlayer == id) ProviderPlayer(provider.address(), onPlayer)
            else {
                if (picture != null) MediaImage(scope.media(picture.source), title, viewer = false)
                PlayButton(title.ifBlank { ui(R.string.youtube_video) }) { onPlayer(id) }
            }
        }
        return
    }
    if (picture != null) {
        val (width, height) = picture.size.pixels()
        ReservedMedia(width, height, tag = "embed-${card.embedId}", heightLimit = null) {
            CardVisual(scope, title, picture, onPlayer, onActions)
        }
    }
}

/**
 * One link card. Fetched pages use the social card (author, caption, statistics, media, provider
 * and footer); cards a webhook or bot wrote use the plain card.
 */
@Composable
private fun LinkCard(
    scope: AccountScope,
    card: FfiLinkCardView,
    custom: Boolean,
    activePlayer: String?,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    val uriHandler = LocalUriHandler.current
    val page = card.page?.address?.takeIf(::isPublicLink)
    if (!custom) {
        val activity = rememberMediaActivity()
        val details = remember(card) { card.presentation() }
        Box(Modifier.fillMaxWidth().then(activity.modifier)) {
            Surface(
                Modifier.fillMaxWidth().testTag("social-embed-${card.embedId}"),
                shape = RoundedCornerShape(20.dp),
                color = MaterialTheme.colorScheme.surfaceContainer,
            ) {
                Column(
                    verticalArrangement = Arrangement.spacedBy(14.dp),
                    modifier = Modifier.padding(14.dp),
                ) {
                    CardAuthor(details)
                    if (details.title.isNotBlank())
                        EmbedCaption(details.title, MaterialTheme.typography.titleSmall)
                    if (details.caption.isNotBlank()) EmbedCaption(details.caption)
                    card.fields.forEach { field ->
                        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(field.label, style = MaterialTheme.typography.labelLarge)
                            EmbedCaption(field.value)
                        }
                    }
                    if (details.statistics.isNotBlank())
                        Text(
                            details.statistics,
                            modifier = Modifier.testTag("embed-statistics"),
                            style = MaterialTheme.typography.labelLarge,
                            fontWeight = FontWeight.SemiBold,
                        )
                    CardMedia(scope, card, activePlayer, onPlayer, onActions)
                    Row(
                        Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            listOfNotNull(card.provider, card.footer)
                                .filter(String::isNotBlank)
                                .distinct()
                                .joinToString(" · "),
                            modifier = Modifier.weight(1f),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        if (page != null)
                            IconButton(onClick = { runCatching { uriHandler.openUri(page) } }) {
                                Icon(
                                    Icons.AutoMirrored.Outlined.OpenInNew,
                                    ui(R.string.open_original),
                                )
                            }
                    }
                }
            }
        }
        return
    }
    val accent =
        card.colour?.let {
            Color(it.red.toInt(), it.green.toInt(), it.blue.toInt())
        }
    Column(
        Modifier.fillMaxWidth()
            .testTag("custom-embed-${card.embedId}")
            .combinedClickable(onClick = {}, onLongClick = onActions)
            .clip(RoundedCornerShape(14.dp))
            .background(MaterialTheme.colorScheme.surface)
            .padding(start = 3.dp)
            .then(if (accent != null) Modifier.background(accent.copy(alpha = .08f)) else Modifier)
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            card.provider
                ?.takeIf { it.isNotBlank() }
                ?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            card.author
                ?.takeIf { it.isNotBlank() }
                ?.let {
                    Text(it, style = MaterialTheme.typography.labelMedium)
                }
            val title = card.title.orEmpty()
            if (title.isNotBlank() || page != null)
                Text(
                    title.ifBlank { page.orEmpty() },
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.primary,
                    modifier =
                        if (page != null)
                            Modifier.clickable { runCatching { uriHandler.openUri(page) } }
                        else Modifier,
                )
            card.description
                ?.takeIf { it.isNotBlank() }
                ?.let {
                    Text(it, style = MaterialTheme.typography.bodyMedium)
                }
            card.fields.forEach { field ->
                Column(Modifier.fillMaxWidth()) {
                    Text(field.label, style = MaterialTheme.typography.labelLarge)
                    Text(field.value, style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
        CardMedia(scope, card, activePlayer, onPlayer, onActions)
        card.footer
            ?.takeIf { it.isNotBlank() }
            ?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(14.dp),
                )
            }
    }
}

/** The social card's author line: a letter tile (the SDK card carries no author picture). */
@Composable
private fun CardAuthor(details: EmbedPresentation) {
    if (details.author.isBlank()) return
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(
            Modifier.size(36.dp)
                .clip(CircleShape)
                .background(MaterialTheme.colorScheme.surfaceContainerHighest),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                details.author.substring(0, details.author.offsetByCodePoints(0, 1)).uppercase(),
                style = MaterialTheme.typography.titleSmall,
                color = MaterialTheme.colorScheme.primary,
            )
        }
        Column(Modifier.weight(1f)) {
            Text(
                details.author,
                style = MaterialTheme.typography.titleSmall,
                maxLines = 2,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
            )
            if (details.handle.isNotBlank())
                Text(
                    details.handle,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                )
        }
    }
}
