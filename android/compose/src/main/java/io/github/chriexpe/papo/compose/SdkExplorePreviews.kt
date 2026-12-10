package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import com.papo.sdk.generated.*

/** Card anatomy, attachment kinds and hidden-text decisions come from the ordinary shared rows. */
@Composable
internal fun ExploreMessageMedia(
    message: FfiMessage,
    onOpen: (ExploreMedia) -> Unit,
    onUnavailable: () -> Unit,
) {
    val view = remember(message) { message.snapshot() }
    val previews = remember(message) { message.linkPreviews() }
    DisposableEffect(previews) {
        onDispose { previews.forEach { (it as? FfiLinkPreview.Card)?.card?.close() } }
    }
    Column(verticalArrangement = Arrangement.spacedBy(LocalMessageAppearance.current.contentGap)) {
        view.attachments.orEmpty().forEach { attachment ->
            val media = attachment.mediaItem()?.let(::exploreMedia)
            if (media != null) ExploreMediaTile(media, onOpen, onUnavailable)
            else Text(ui(R.string.media_unavailable), color = MaterialTheme.colorScheme.error)
        }
        previews.forEach { preview ->
            when (preview) {
                is FfiLinkPreview.Media ->
                    exploreMedia(preview.picture.mediaItem(preview.title ?: "GIF"))?.let {
                        ExploreMediaTile(it, onOpen, onUnavailable)
                    }
                is FfiLinkPreview.Card -> {
                    val card = remember(preview.card) { preview.card.snapshot() }
                    val original =
                        remember(message, card.embedId) {
                            view.embeds.orEmpty().firstOrNull { it.id == card.embedId }
                        }
                    DisposableEffect(card) {
                        onDispose {
                            (card.video as? FfiCardVideo.Provider)?.player?.close()
                            card.track?.close()
                        }
                    }
                    val visual: @Composable () -> Unit = {
                        ExploreCardVisual(card, onOpen, onUnavailable)
                    }
                    if (original?.sourceType == "custom")
                        SdkCustomEmbedCard(card, original, onUnavailable, visual)
                    else SdkSocialEmbedCard(card, visual)
                }
            }
        }
    }
}

@Composable
private fun ExploreCardVisual(
    card: FfiLinkCardView,
    onOpen: (ExploreMedia) -> Unit,
    onUnavailable: () -> Unit,
) {
    val title = card.title ?: ui(R.string.image_preview)
    when (val video = card.video) {
        is FfiCardVideo.Clip ->
            exploreMedia(
                    SdkMessageMediaItem(
                        video.source,
                        FfiAttachmentKind.VIDEO,
                        title,
                        video.size,
                        video.mime,
                        poster = card.picture?.source,
                        context = card.nativeContext(),
                    )
                )
                ?.let {
                    ExploreMediaTile(it, onOpen, onUnavailable)
                }
        is FfiCardVideo.Provider -> {
            val picture = card.picture?.let { exploreMedia(it.mediaItem(title)) }
            val player = video.player
            val aspect = remember(player) { player?.snapshot()?.aspect ?: 16f / 9f }
            ReservedMedia(0, 0, fallback = aspect, tag = "explore-provider-${card.embedId}") {
                picture?.let { ExploreImage(it.asset, title, onUnavailable) }
                PlayButton(title, onUnavailable)
            }
        }
        null ->
            card.picture?.let { picture ->
                exploreMedia(picture.mediaItem(title).copy(context = card.nativeContext()))?.let {
                    ExploreMediaTile(it, onOpen, onUnavailable)
                }
            }
    }
}
