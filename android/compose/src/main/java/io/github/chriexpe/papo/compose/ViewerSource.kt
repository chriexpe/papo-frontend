package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*

/** A viewer keeps its original selector only while a fresh shared projection still admits it. */
internal fun viewerSourceRetained(
    original: SdkMessageMediaItem,
    admitted: List<SdkMessageMediaItem>,
): Boolean = admitted.any { it.admits(original) }

private fun SdkMessageMediaItem.admits(original: SdkMessageMediaItem): Boolean =
    source == original.source && kind == original.kind && !blocked && (!hidden || original.hidden)

/** Replacement publication refreshes display metadata too; the player handoff is native-only. */
internal fun FfiMessage.retainedViewerSource(original: SdkMessageMediaItem): SdkMessageMediaItem? {
    val view = snapshot()
    val previews = linkPreviews()
    val candidates = ownedGifCandidates()
    return try {
        val admitted =
            view.attachments.orEmpty().mapNotNull { attachment ->
                attachment
                    .mediaItem()
                    ?.copy(
                        ownedGif =
                            candidates.firstOrNull {
                                (it.source as? FfiOwnedGifSource.Attachment)?.id == attachment.id
                            }
                    )
            } +
                previews.flatMap { preview ->
                    when (preview) {
                        is FfiLinkPreview.Media ->
                            listOf(
                                preview.picture
                                    .mediaItem(preview.title.orEmpty())
                                    .copy(
                                        gif = favoriteGifForEmbed(preview.embedId),
                                        ownedGif =
                                            candidates.firstOrNull {
                                                (it.source as? FfiOwnedGifSource.EmbedImage)
                                                    ?.embed == preview.embedId
                                            },
                                    )
                            )
                        is FfiLinkPreview.Card -> {
                            val card = preview.card.snapshot()
                            try {
                                val context = card.nativeContext()
                                buildList {
                                    card.picture?.let {
                                        add(
                                            it.mediaItem(card.title.orEmpty())
                                                .copy(context = context)
                                        )
                                    }
                                    (card.video as? FfiCardVideo.Clip)?.let {
                                        add(
                                            SdkMessageMediaItem(
                                                it.source,
                                                FfiAttachmentKind.VIDEO,
                                                card.title.orEmpty(),
                                                it.size,
                                                it.mime,
                                                poster = card.picture?.source,
                                                context = context,
                                            )
                                        )
                                    }
                                }
                            } finally {
                                (card.video as? FfiCardVideo.Provider)?.player?.close()
                                card.track?.close()
                            }
                        }
                    }
                }
        admitted.firstOrNull { it.admits(original) }?.copy(playback = original.playback)
    } finally {
        previews.forEach { (it as? FfiLinkPreview.Card)?.card?.close() }
    }
}
