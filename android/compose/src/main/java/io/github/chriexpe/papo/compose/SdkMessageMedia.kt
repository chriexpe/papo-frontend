package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import com.papo.sdk.generated.*

/** Native display fields remain beside the original shared selector and admission metadata. */
internal data class SdkMessageMediaItem(
    val source: FfiMediaSource,
    val kind: FfiAttachmentKind,
    val title: String,
    val size: FfiMediaSize = FfiMediaSize.Unknown,
    val mime: String = "",
    val poster: FfiMediaSource? = null,
    val hidden: Boolean = false,
    val blocked: Boolean = false,
    val playback: PlaybackHandle? = null,
    val sizeBytes: Long? = null,
    val spoiler: Boolean = false,
    val gif: FfiGif? = null,
    val ownedGif: FfiOwnedGifCandidate? = null,
    val context: SdkEmbedContext? = null,
)

internal fun FfiAttachment.mediaItem(): SdkMessageMediaItem? = id?.let {
    SdkMessageMediaItem(
        FfiMediaSource.Attachment(it),
        kind,
        originalFileName ?: ui(R.string.media),
        mediaSize,
        mimeType.orEmpty(),
        thumbnailId?.let { id -> FfiMediaSource.Thumbnail(id) },
        hiddenUntilRevealed,
        moderation == FfiModeration.BLOCKED,
        sizeBytes = sizeBytes,
        spoiler = spoiler == true,
    )
}

internal fun FfiCardPicture.mediaItem(title: String) =
    SdkMessageMediaItem(source, kind, title, size, mime.orEmpty())

internal fun FfiMediaSize.dimensions(): Pair<Int, Int> =
    when (this) {
        is FfiMediaSize.Exact -> widthPx.toInt() to heightPx.toInt()
        is FfiMediaSize.Shape -> widthPx.toInt() to heightPx.toInt()
        FfiMediaSize.Unknown -> 0 to 0
    }

@Composable
internal fun SdkMessageMedia(
    owner: SdkSessionOwner,
    message: FfiMessage,
    onOpen: (SdkMessageMediaItem) -> Unit,
    onActions: () -> Unit,
    onEmbedActions: ((String) -> Unit)? = null,
) {
    val view = remember(message) { message.snapshot() }
    val previews = remember(message) { message.linkPreviews() }
    val gifs = remember(message) { message.ownedGifCandidates() }
    DisposableEffect(previews) {
        onDispose { previews.forEach { (it as? FfiLinkPreview.Card)?.card?.close() } }
    }
    Column(verticalArrangement = Arrangement.spacedBy(LocalMessageAppearance.current.contentGap)) {
        view.attachments.orEmpty().forEach { attachment ->
            attachment.mediaItem()?.let { item ->
                val candidate = gifs.firstOrNull {
                    (it.source as? FfiOwnedGifSource.Attachment)?.id == attachment.id
                }
                key(item.source) {
                    SdkMediaTile(owner, item.copy(ownedGif = candidate), onOpen, onActions)
                }
            }
        }
        previews.forEach { preview ->
            SdkEmbedPreview(owner, preview, message, gifs, onOpen, onActions, onEmbedActions)
        }
    }
}
