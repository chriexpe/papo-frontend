package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*

/** A viewer keeps its original selector only while a fresh shared projection still admits it. */
internal fun viewerSourceRetained(
    original: SdkMessageMediaItem,
    admitted: List<SdkMessageMediaItem>,
): Boolean = admitted.any {
    it.source == original.source &&
        it.kind == original.kind &&
        !it.blocked &&
        (!it.hidden || original.hidden)
}

internal fun FfiMessage.retainsViewerSource(original: SdkMessageMediaItem): Boolean {
    val view = snapshot()
    val parsed = parseMessageContent(view.content.orEmpty())
    val projection = directMedia(parsed)
    val previews = linkPreviews()
    return try {
        val admitted =
            view.attachments.orEmpty().mapNotNull { it.mediaItem() } +
                projection.media.map { it.mediaItem() } +
                previews.flatMap { preview ->
                    when (preview) {
                        is FfiLinkPreview.Media ->
                            listOf(preview.picture.mediaItem(preview.title.orEmpty()))
                        is FfiLinkPreview.Card -> {
                            val card = preview.card.snapshot()
                            try {
                                buildList {
                                    card.picture?.let { add(it.mediaItem(card.title.orEmpty())) }
                                    (card.video as? FfiCardVideo.Clip)?.let {
                                        add(
                                            SdkMessageMediaItem(
                                                it.source,
                                                FfiAttachmentKind.VIDEO,
                                                card.title.orEmpty(),
                                                it.size,
                                                it.mime,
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
        viewerSourceRetained(original, admitted)
    } finally {
        previews.forEach { (it as? FfiLinkPreview.Card)?.card?.close() }
        projection.content.close()
        parsed.close()
    }
}
