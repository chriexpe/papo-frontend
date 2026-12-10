package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import com.papo.sdk.generated.*

/** One native viewer's rendering inputs; the host owns the original source/observation lifetime. */
internal data class SdkViewerMedia(
    val input: SdkMediaInput,
    val title: String,
    val kind: FfiAttachmentKind,
    val size: FfiMediaSize = FfiMediaSize.Unknown,
    val mime: String = "",
    val poster: SdkMediaInput? = null,
    val playback: PlaybackHandle? = null,
    val original: SdkMessageMediaItem? = null,
)

internal fun SdkMessageMediaItem.viewer(owner: SdkSessionOwner) =
    SdkViewerMedia(
        SdkMediaInput.Source(owner, source),
        title,
        kind,
        size,
        mime,
        poster?.let { SdkMediaInput.Source(owner, it) },
        playback,
        this,
    )

@Composable
internal fun SdkOpenedMedia(owner: SdkSessionOwner, media: SdkViewerMedia, onClose: () -> Unit) {
    val dimensions = media.size.dimensions()
    val item = media.original
    MediaViewer(
        input = media.input,
        id = sdkMediaImage(media.input).identity,
        title = media.title,
        kind =
            when (media.kind) {
                FfiAttachmentKind.IMAGE -> "image"
                FfiAttachmentKind.GIF -> "gif"
                FfiAttachmentKind.VIDEO -> "video"
                FfiAttachmentKind.AUDIO -> "audio"
                FfiAttachmentKind.FILE -> "file"
            },
        onClose = onClose,
        playback = media.playback,
        mime = media.mime,
        width = dimensions.first,
        height = dimensions.second,
        poster = media.poster,
        hideTitle = item?.context != null,
        actions = {
            if (item != null && (item.gif != null || item.ownedGif != null)) SdkGifStar(owner, item)
        },
        overlay = { item?.context?.let { SdkEmbedVideoOverlay(it) } },
    )
}
