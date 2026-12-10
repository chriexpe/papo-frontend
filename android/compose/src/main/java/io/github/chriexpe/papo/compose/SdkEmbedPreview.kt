@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

/** Original custom/social card layouts consume only shared admitted card anatomy and media. */
@Composable
internal fun SdkEmbedPreview(
    owner: SdkSessionOwner,
    preview: FfiLinkPreview,
    message: FfiMessage,
    ownedGifs: List<FfiOwnedGifCandidate>,
    onOpen: (SdkMessageMediaItem) -> Unit,
    onActions: () -> Unit,
    onEmbedActions: ((String) -> Unit)? = null,
) {
    when (preview) {
        is FfiLinkPreview.Media -> {
            val gif =
                remember(message, preview.embedId) { message.favoriteGifForEmbed(preview.embedId) }
            val item =
                remember(preview, gif, ownedGifs) {
                    preview.picture
                        .mediaItem(preview.title ?: "GIF")
                        .copy(
                            gif = gif,
                            ownedGif =
                                ownedGifs.firstOrNull {
                                    (it.source as? FfiOwnedGifSource.EmbedImage)?.embed ==
                                        preview.embedId
                                },
                        )
                }
            SdkMediaTile(owner, item, onOpen, onActions)
            val page = preview.page
            if (item.kind == FfiAttachmentKind.GIF && page != null) {
                val handler = LocalUriHandler.current
                val provider =
                    remember(message, preview.embedId) {
                        message
                            .snapshot()
                            .embeds
                            .orEmpty()
                            .firstOrNull { it.id == preview.embedId }
                            ?.let { it.provider ?: it.siteName }
                    }
                TextButton(onClick = { runCatching { handler.openUri(page.address) } }) {
                    Text(provider ?: ui(R.string.open_original))
                }
            }
        }
        is FfiLinkPreview.Card -> {
            val card = remember(preview.card) { preview.card.snapshot() }
            val original =
                remember(message, card.embedId) {
                    message.snapshot().embeds.orEmpty().firstOrNull { it.id == card.embedId }
                }
            DisposableEffect(card) {
                onDispose {
                    (card.video as? FfiCardVideo.Provider)?.player?.close()
                    card.track?.close()
                }
            }
            val media: @Composable () -> Unit = { SdkEmbedVisual(owner, card, onOpen, onActions) }
            if (original?.sourceType == "custom")
                SdkCustomEmbedCard(
                    card,
                    original,
                    { if (onEmbedActions != null) onEmbedActions(card.embedId) else onActions() },
                    media,
                )
            else SdkSocialEmbedCard(card, media)
        }
    }
}

@Composable
private fun SdkEmbedVisual(
    owner: SdkSessionOwner,
    card: FfiLinkCardView,
    onOpen: (SdkMessageMediaItem) -> Unit,
    onActions: () -> Unit,
) {
    val context = remember(card) { card.nativeContext() }
    val title = card.title ?: ui(R.string.image_preview)
    when (val video = card.video) {
        is FfiCardVideo.Clip ->
            SdkMediaTile(
                owner,
                SdkMessageMediaItem(
                    video.source,
                    FfiAttachmentKind.VIDEO,
                    title,
                    video.size,
                    video.mime,
                    poster = card.picture?.source,
                    context = context,
                ),
                onOpen,
                onActions,
            )
        is FfiCardVideo.Provider -> {
            if (video.player != null) SdkProviderPreview(owner, video.player!!, card.picture, title)
            else
                card.picture?.let {
                    SdkMediaTile(
                        owner,
                        it.mediaItem(title).copy(context = context),
                        onOpen,
                        onActions,
                    )
                }
        }
        null -> {
            if (card.track != null) SdkProviderPreview(owner, card.track!!, card.picture, title)
            else
                card.picture?.let {
                    SdkMediaTile(
                        owner,
                        it.mediaItem(title).copy(context = context),
                        onOpen,
                        onActions,
                    )
                }
        }
    }
}

@Composable
private fun SdkProviderPreview(
    owner: SdkSessionOwner,
    provider: FfiProviderPlayer,
    poster: FfiCardPicture?,
    title: String,
) {
    val view = remember(provider) { provider.snapshot() }
    val player = LocalSdkInlinePlayer.current ?: remember { mutableStateOf<Any?>(null) }
    ReservedMedia(0, 0, fallback = view.aspect, tag = "embed-provider-${view.key}") {
        if (player.value == provider) ProviderPlayer(provider) { player.value = null }
        else {
            poster?.let {
                MediaImage(
                    SdkMediaInput.Source(owner, it.source),
                    title,
                    onClick = { player.value = provider },
                )
            }
            PlayButton(title.ifBlank { view.name }) { player.value = provider }
        }
    }
}

@Composable
internal fun SdkCustomEmbedCard(
    card: FfiLinkCardView,
    original: FfiEmbed,
    onActions: () -> Unit,
    media: @Composable () -> Unit,
) {
    val handler = LocalUriHandler.current
    val accent = card.colour?.color()
    Column(
        Modifier.testTag("custom-embed-${card.embedId}")
            .combinedClickable(onClick = {}, onLongClick = onActions)
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(MaterialTheme.colorScheme.surface)
            .padding(start = 3.dp)
            .then(if (accent != null) Modifier.background(accent.copy(alpha = .08f)) else Modifier)
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            card.provider?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            card.author?.let {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(it, style = MaterialTheme.typography.labelMedium)
                }
            }
            (card.title ?: card.page?.address)?.let { title ->
                Text(
                    title,
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.primary,
                    modifier =
                        if (card.page != null)
                            Modifier.clickable {
                                runCatching { handler.openUri(card.page!!.address) }
                            }
                        else Modifier,
                )
            }
            card.description?.let { Text(it, style = MaterialTheme.typography.bodyMedium) }
            if (card.fields.isNotEmpty())
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    card.fields.forEach { field ->
                        val inline =
                            original.fields
                                .orEmpty()
                                .firstOrNull {
                                    it.name?.trim() == field.label &&
                                        it.value?.trim() == field.value
                                }
                                ?.inline == true
                        Column(
                            if (inline) Modifier.widthIn(min = 100.dp, max = 200.dp)
                            else Modifier.fillMaxWidth()
                        ) {
                            Text(field.label, style = MaterialTheme.typography.labelLarge)
                            Text(field.value, style = MaterialTheme.typography.bodyMedium)
                        }
                    }
                }
        }
        media()
        card.footer?.let {
            Text(
                it,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(14.dp),
            )
        }
    }
}
