package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import com.papo.sdk.generated.FfiAttachmentKind
import java.io.IOException
import kotlinx.coroutines.flow.flowOf

/** Original native viewer, zoom and player handoff over fixed local sample bytes. */
@Composable
internal fun ExploreMediaViewer(media: ExploreMedia, onClose: () -> Unit) {
    val context = LocalContext.current
    val item = media.item
    val (width, height) = item.size.dimensions()
    val kind =
        when (item.kind) {
            FfiAttachmentKind.GIF -> "gif"
            FfiAttachmentKind.IMAGE -> "image"
            FfiAttachmentKind.VIDEO -> "video"
            FfiAttachmentKind.AUDIO -> "audio"
            FfiAttachmentKind.FILE -> "file"
        }
    var controls by remember(media) { mutableStateOf(true) }
    NativeMediaViewer(
        id = "local-sample/${item.source}",
        title = item.title,
        kind = kind,
        initialWidth = width,
        initialHeight = height,
        onClose = onClose,
        save = { throw IOException(ui(R.string.sdk_explore_export_gap)) },
    ) { scale, pan, onRatio, onControls ->
        if (kind in listOf("audio", "video")) {
            ExplorePlayable(
                media,
                true,
                {},
                onRatio,
                onFullscreen = { onClose() },
                fullscreen = true,
                scale = scale,
                pan = pan,
                onControls = {
                    controls = it
                    onControls(it)
                },
            )
            if (kind == "video" && controls) item.context?.let { SdkEmbedVideoOverlay(it) }
        } else {
            val image =
                remember(media.asset) {
                    CachedImage("local-sample/${media.asset}") { context.assets.open(media.asset) }
                }
            NativeViewerImage(media.asset, item.title, { flowOf(image) }, onRatio)
        }
    }
}
