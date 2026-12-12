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
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.InsertDriveFile
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import androidx.core.graphics.ColorUtils
import com.papo.sdk.generated.FfiAttachment
import com.papo.sdk.generated.FfiAttachmentKind
import com.papo.sdk.generated.FfiCardPicture
import com.papo.sdk.generated.FfiCardVideo
import com.papo.sdk.generated.FfiGif
import com.papo.sdk.generated.FfiLinkCardView
import com.papo.sdk.generated.FfiLinkPreview
import com.papo.sdk.generated.FfiMediaSize
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiModeration
import com.papo.sdk.generated.FfiOwnedGifCandidate
import com.papo.sdk.generated.FfiOwnedGifSource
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
    /** A card's long press, with its embed id (its actions can edit that card). */
    onCardActions: (String) -> Unit = { onActions() },
) {
    val scope = LocalAccountScope.current ?: return
    val source = message.message ?: return
    val view = remember(source) { source.snapshot() }
    val previews =
        remember(source) { runCatching { source.linkPreviews() }.getOrDefault(emptyList()) }
    // The GIFs this message holds that this account may keep a copy of.
    val keepable =
        remember(source) { runCatching { source.ownedGifCandidates() }.getOrDefault(emptyList()) }
    view.attachments.orEmpty().forEach { attachment ->
        val candidate = keepable.firstOrNull {
            (it.source as? FfiOwnedGifSource.Attachment)?.id == attachment.id
        }
        ReceivedAttachment(scope, attachment, candidate, activePlayer, onPlayer, onActions)
    }
    // At most three previews, in link order (design §15.1); a fourth link stays text.
    previews.take(MAX_PREVIEWS).forEach { preview ->
        when (preview) {
            is FfiLinkPreview.Media ->
                PreviewPicture(
                    scope,
                    preview.embedId,
                    preview.title.orEmpty(),
                    preview.picture,
                    provider =
                        remember(source, preview.embedId) {
                            runCatching { source.favoriteGifForEmbed(preview.embedId) }.getOrNull()
                        },
                    candidate =
                        keepable.firstOrNull {
                            (it.source as? FfiOwnedGifSource.EmbedImage)?.embed == preview.embedId
                        },
                    onPlayer,
                    onActions,
                )
            is FfiLinkPreview.Card -> {
                val card = remember(preview) { preview.card.snapshot() }
                LinkCard(scope, card, activePlayer, onPlayer) { onCardActions(card.embedId) }
            }
        }
    }
}

private const val MAX_PREVIEWS = 3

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
    keepable: FfiOwnedGifCandidate?,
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
                if (attachment.kind == FfiAttachmentKind.GIF) GifStar(scope, null, keepable)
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
            Icon(Icons.AutoMirrored.Outlined.InsertDriveFile, null, Modifier.padding(end = 12.dp))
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
                    Icon(Icons.AutoMirrored.Outlined.OpenInNew, ui(R.string.open_named, name))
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
    provider: FfiGif?,
    candidate: FfiOwnedGifCandidate?,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    val (width, height) = picture.size.pixels()
    ReservedMedia(width, height, fallback = 4f / 3f, tag = "embed-$embedId") {
        CardVisual(scope, title, picture, onPlayer, onActions)
        if (picture.kind == FfiAttachmentKind.GIF) GifStar(scope, provider, candidate)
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

/**
 * A card's media: the server's relay of a clip, a provider's player behind its poster (a press
 * anywhere on the poster plays it, design §15.3), or the picture, which opens the viewer.
 */
@Composable
private fun CardMedia(
    scope: AccountScope,
    card: FfiLinkCardView,
    rule: Color,
    activePlayer: String?,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    val title = card.title.orEmpty()
    val picture = card.picture
    val provider: FfiProviderPlayer? = (card.video as? FfiCardVideo.Provider)?.player ?: card.track
    val video = card.video
    if (video is FfiCardVideo.Clip) {
        val (width, height) = video.size.pixels()
        val media = scope.media(video.source)
        ReservedMedia(width, height, tag = "embed-${card.embedId}") {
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
    if (provider != null) {
        val (width, height) = picture?.size?.pixels() ?: (0 to 0)
        val id = "${scope.account.serverId}/${scope.account.userId}/player/${card.embedId}"
        val name = card.provider.orEmpty()
        ReservedMedia(width, height, tag = "embed-${card.embedId}") {
            if (activePlayer == id) ProviderPlayer(provider.address(), onPlayer)
            else {
                Box(
                    Modifier.matchParentSize()
                        .combinedClickable(
                            onClickLabel =
                                if (title.isBlank())
                                    ui(R.string.provider_video_label_untitled, name)
                                else ui(R.string.provider_video_label, name, title),
                            onClick = { onPlayer(id) },
                            onLongClick = onActions,
                        )
                ) {
                    if (picture != null)
                        MediaImage(scope.media(picture.source), title, viewer = false)
                }
                if (name.isNotBlank())
                    Row(
                        Modifier.align(Alignment.TopStart)
                            .padding(8.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(Color.Black.copy(alpha = .55f))
                            .padding(horizontal = 8.dp, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        LetterTile(name, rule)
                        Text(name, style = MaterialTheme.typography.labelSmall, color = Color.White)
                    }
                PlayButton(title.ifBlank { name }) { onPlayer(id) }
            }
        }
        return
    }
    if (picture != null) {
        val (width, height) = picture.size.pixels()
        // Without the server's size, a card picture reserves 1.91 : 1 (design §15.1).
        ReservedMedia(width, height, fallback = 1.91f, tag = "embed-${card.embedId}") {
            CardVisual(scope, title, picture, onPlayer, onActions)
        }
    }
}

/**
 * One link card (design §15.1): a 2 dp rule in the embed's colour, then each part the server sent,
 * in order: the provider line, the title (the page's link), two lines of description, the fields
 * three to a row, the media, and the footer. One anatomy for every kind of page.
 */
@Composable
private fun LinkCard(
    scope: AccountScope,
    card: FfiLinkCardView,
    activePlayer: String?,
    onPlayer: (String?) -> Unit,
    onActions: () -> Unit,
) {
    LinkCardLayout(card, onActions) { rule ->
        CardMedia(scope, card, rule, activePlayer, onPlayer, onActions)
    }
}

/**
 * A link card's anatomy around its [media], which gets the card's rule colour: the timeline draws
 * the server's media there, the embed editor's preview its placeholders.
 */
@Composable
internal fun LinkCardLayout(
    card: FfiLinkCardView,
    onActions: () -> Unit = {},
    media: @Composable (rule: Color) -> Unit,
) {
    val uriHandler = LocalUriHandler.current
    // The same rule as links in message text.
    val page = card.page?.address?.let { markdownHref("", it) }
    val surface = MaterialTheme.colorScheme.background
    val strong = MaterialTheme.colorScheme.outline
    val rule =
        remember(card.colour, surface, strong) {
            card.colour?.let {
                cardRule(Color(it.red.toInt(), it.green.toInt(), it.blue.toInt()), surface)
            } ?: strong
        }
    val provider = card.provider ?: card.page?.host
    val cardProvider = card.provider
    val cardAuthor = card.author
    val words =
        if (cardProvider != null && cardAuthor != null)
            ui(R.string.embed_provider_author, cardProvider, cardAuthor)
        else cardProvider ?: cardAuthor
    val title = card.title
    val label =
        when {
            title != null -> ui(R.string.link_preview_label, provider.orEmpty(), title)
            else -> ui(R.string.link_preview_label_untitled, provider.orEmpty())
        }
    Row(
        Modifier.fillMaxWidth()
            // The 2 dp rule, drawn behind: the card's height is its parts', media included.
            .drawBehind { drawRect(rule, size = Size(2.dp.toPx(), size.height)) }
            .testTag("link-card-${card.embedId}")
            .semantics(mergeDescendants = false) { contentDescription = label }
            .combinedClickable(onClick = {}, onLongClick = onActions)
    ) {
        Column(
            Modifier.padding(start = 12.dp).weight(1f),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (words != null)
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    LetterTile(words, rule)
                    Text(
                        words,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            if (title != null)
                Text(
                    title,
                    style = MaterialTheme.typography.bodyMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier =
                        if (page != null)
                            Modifier.clickable(onClickLabel = ui(R.string.open_original)) {
                                runCatching { uriHandler.openUri(page) }
                            }
                        else Modifier,
                )
            card.description?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (card.fields.isNotEmpty())
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    card.fields.take(MAX_FIELDS).chunked(FIELDS_PER_ROW).forEach { line ->
                        Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                            line.forEach { field ->
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        field.label,
                                        style = MaterialTheme.typography.labelSmall,
                                        fontWeight = FontWeight.Medium,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        field.value,
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurface,
                                        maxLines = 2,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                            // A short last row keeps its columns where the full rows have them.
                            repeat(FIELDS_PER_ROW - line.size) { Spacer(Modifier.weight(1f)) }
                        }
                    }
                }
            media(rule)
            card.footer?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

private const val MAX_FIELDS = 6
private const val FIELDS_PER_ROW = 3

/** A 12 dp tile with the first letter of [name], standing in for the favicon (design §15.2). */
@Composable
private fun LetterTile(name: String, fill: Color) {
    val letter = name.firstOrNull { it.isLetterOrDigit() }?.uppercase().orEmpty()
    val ink =
        if (
            ColorUtils.calculateContrast(android.graphics.Color.WHITE, fill.toArgb()) >=
                ColorUtils.calculateContrast(android.graphics.Color.BLACK, fill.toArgb())
        )
            Color.White
        else Color.Black
    Box(
        Modifier.size(12.dp).clip(RoundedCornerShape(3.dp)).background(fill),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            letter,
            color = ink,
            fontSize = 8.sp,
            lineHeight = 8.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}

/** Contrast a card's rule holds on the message list (design §15.1). */
private const val CARD_RULE_CONTRAST = 3.0

/**
 * A card's rule in its embed's [colour]: its hue kept, its lightness moved toward the text until it
 * holds 3:1 on [surface]. A colour that already does keeps its lightness.
 */
internal fun cardRule(colour: Color, surface: Color): Color {
    val background = surface.toArgb()
    val lab = DoubleArray(3)
    ColorUtils.colorToLAB(colour.toArgb(), lab)
    val surfaceLab = DoubleArray(3)
    ColorUtils.colorToLAB(background, surfaceLab)
    // Toward the text: darker on a light list, lighter on a dark one.
    val step = if (surfaceLab[0] > 50) -2.0 else 2.0
    var lightness = lab[0]
    while (true) {
        val candidate = ColorUtils.LABToColor(lightness, lab[1], lab[2])
        val next = lightness + step
        if (
            ColorUtils.calculateContrast(candidate, background) >= CARD_RULE_CONTRAST ||
                next !in 0.0..100.0
        )
            return Color(candidate)
        lightness = next
    }
}
