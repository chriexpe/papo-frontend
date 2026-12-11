package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.RestartAlt
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.papo.sdk.generated.FfiCropRect
import com.papo.sdk.generated.FfiImageFormat
import com.papo.sdk.generated.FfiStagedAttachment
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.hazeSource
import kotlin.math.min
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * What a picture is framed for (desktop's `Use`): the shape it is cut to, or none for an
 * attachment, where the sender picks one. The SDK does the cutting, scaling and encoding.
 */
internal enum class ImageUse(val aspect: Float?) {
    /** The profile photo: a circle, 1 : 1. */
    Avatar(1f),
    /** The profile banner: 3 : 1. */
    Banner(3f),
    /** The server's picture: the rail tile's rounded square, 1 : 1. */
    ServerImage(1f),
    /** A server sticker (custom emoji): square or the picture's own shape. */
    Emoji(null),
    /** A webhook's picture: a circle, 1 : 1, as a profile photo. */
    WebhookImage(1f),
    /** A picture in the composer's tray: original, square or 16 : 9. */
    Attachment(null),
}

/**
 * A staged picture the editor frames. [width] and [height] are the SDK's, as displayed (its
 * orientation applied), so the crop the editor sends is in the same pixels the SDK cuts. [preview]
 * is the picked file, shown while framing.
 */
internal data class EditorPicture(
    val staged: FfiStagedAttachment,
    val preview: Uri,
    val name: String,
    val width: Int,
    val height: Int,
    /** An animated GIF, which the SDK takes only as it is (a sticker). */
    val animatedGif: Boolean = false,
)

/** A pick the SDK can't frame: more than one frame, which it can't turn or cut. */
internal class AnimatedPictureException : Exception()

/**
 * Copies the picture at [uri] into the SDK's staging and reads its size there. Throws when it can't
 * be read or staged, and [AnimatedPictureException] for an animation, unless [gifAsIs] lets an
 * animated GIF through untouched (a sticker); the staged copy is released then.
 */
internal suspend fun AccountScope.stagePicture(
    context: Context,
    uri: Uri,
    gifAsIs: Boolean = false,
): EditorPicture {
    val input = session.beginAttachmentInput()
    try {
        input.copyFrom(context, uri)
        input.finish()
    } catch (failure: Throwable) {
        input.cancel()
        throw failure
    }
    val staged = input.pending().wait()
    try {
        val info = session.inspectImage(staged)
        val gif = info.animated && info.format == FfiImageFormat.GIF
        if (info.animated && !(gifAsIs && gif)) throw AnimatedPictureException()
        return EditorPicture(
            staged,
            uri,
            context.describe(uri).name,
            info.width.toInt(),
            info.height.toInt(),
            animatedGif = gif,
        )
    } catch (failure: Throwable) {
        staged.release()
        throw failure
    }
}

/**
 * The image editor (§14.10, in the established Android layout): drag to move, pinch or the slider
 * to zoom, the frame drawn in the use's shape, and for an attachment the shape chips. Save hands
 * the crop, in the picture's pixels (none for the whole picture), to [onApply]; the editor stays
 * open with its progress while that runs, shows its failure, and closes when it is done.
 */
@Composable
internal fun ImageEditor(
    picture: EditorPicture,
    use: ImageUse,
    initial: FfiCropRect? = null,
    onDismiss: () -> Unit,
    /**
     * More of what is being made, under the framing (a sticker's name and how it will look), given
     * the part kept; [canSave] holds Save while it isn't complete.
     */
    details: (@Composable ColumnScope.(CropFrame, aspect: Float) -> Unit)? = null,
    canSave: Boolean = true,
    saveLabel: String? = null,
    onApply: suspend (FfiCropRect?) -> Unit,
) {
    val coroutines = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    val opened = remember(picture) { reopenedFraming(initial, picture.width, picture.height) }
    var zoom by rememberSaveable(picture.staged) { mutableFloatStateOf(opened.zoom) }
    var centerX by rememberSaveable(picture.staged) { mutableFloatStateOf(opened.centerX) }
    var centerY by rememberSaveable(picture.staged) { mutableFloatStateOf(opened.centerY) }
    var shape by
        rememberSaveable(picture.staged) {
            // A sticker starts square, as before.
            mutableStateOf(
                if (use == ImageUse.Emoji && initial == null) FrameShape.Square else opened.shape
            )
        }
    val aspect = use.aspect ?: shape.aspect ?: (picture.width.toFloat() / picture.height)
    val crop = cropFrame(picture.width, picture.height, aspect, zoom, centerX, centerY)
    val title =
        when (use) {
            ImageUse.Avatar,
            ImageUse.WebhookImage -> ui(R.string.adjust_profile_photo)
            ImageUse.Banner -> ui(R.string.adjust_banner)
            ImageUse.ServerImage -> ui(R.string.adjust_server_picture)
            ImageUse.Emoji -> ui(R.string.new_sticker)
            ImageUse.Attachment -> ui(R.string.edit_image)
        }
    fun update(value: Float, x: Float = centerX, y: Float = centerY) {
        val next = cropFrame(picture.width, picture.height, aspect, value, x, y)
        zoom = value.coerceIn(1f, MOST_ZOOM)
        centerX = next.x + next.width / 2
        centerY = next.y + next.height / 2
    }
    Dialog(
        onDismissRequest = { if (!busy) onDismiss() },
        properties =
            DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        val haze = remember { HazeState() }
        CompositionLocalProvider(LocalHaze provides haze) {
            Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                Column(
                    Modifier.fillMaxSize()
                        .navigationBarsPadding()
                        .imePadding()
                        .testTag("media-editor")
                ) {
                    SettingsHeader(title, { if (!busy) onDismiss() }, enabled = !busy)
                    Column(
                        Modifier.weight(1f)
                            .verticalScroll(rememberScrollState())
                            .hazeSource(haze)
                            .padding(horizontal = 16.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Text(
                            "${picture.name} · ${picture.width} × ${picture.height}",
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        CropStage(picture, use, aspect, crop, busy, zoom, ::update) {
                            centroid,
                            pan,
                            scale,
                            frame ->
                            val oldScale = frame.width / (picture.width * crop.width)
                            val newZoom = (zoom * scale).coerceIn(1f, MOST_ZOOM)
                            val after =
                                cropFrame(
                                    picture.width,
                                    picture.height,
                                    aspect,
                                    newZoom,
                                    centerX,
                                    centerY,
                                )
                            val newScale = frame.width / (picture.width * after.width)
                            // The point under the fingers stays under them while zooming.
                            val keep = 1 / oldScale - 1 / newScale
                            update(
                                newZoom,
                                centerX +
                                    ((centroid.x - frame.center.x) * keep - pan.x / newScale) /
                                        picture.width,
                                centerY +
                                    ((centroid.y - frame.center.y) * keep - pan.y / newScale) /
                                        picture.height,
                            )
                        }
                        Text(
                            ui(R.string.drag_to_reposition_pinch_or_use_the_slider_to_zoom),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Text(
                                "${(zoom * 100).roundToInt()}%",
                                style = MaterialTheme.typography.labelLarge,
                            )
                            Slider(
                                zoom,
                                { update(it) },
                                Modifier.weight(1f).testTag("crop-zoom").semantics {
                                    contentDescription = ui(R.string.crop_zoom)
                                    stateDescription = "${(zoom * 100).roundToInt()} percent"
                                },
                                enabled = !busy,
                                valueRange = 1f..MOST_ZOOM,
                            )
                            IconButton(
                                enabled = !busy,
                                onClick = {
                                    zoom = 1f
                                    centerX = .5f
                                    centerY = .5f
                                },
                            ) {
                                Icon(Icons.Outlined.RestartAlt, ui(R.string.reset_crop))
                            }
                        }
                        if (use == ImageUse.Emoji)
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                listOf(
                                        FrameShape.Square to uiLabel("Square"),
                                        FrameShape.Original to ui(R.string.original_shape),
                                    )
                                    .forEach { (value, label) ->
                                        FilterChip(
                                            shape == value,
                                            {
                                                shape = value
                                                zoom = 1f
                                                centerX = .5f
                                                centerY = .5f
                                            },
                                            label = { Text(label) },
                                            enabled = !busy,
                                        )
                                    }
                            }
                        details?.invoke(this, crop, aspect)
                        if (use == ImageUse.Attachment)
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                listOf(
                                        FrameShape.Original to ui(R.string.original_shape),
                                        FrameShape.Square to uiLabel("Square"),
                                        FrameShape.Wide to "16:9",
                                    )
                                    .forEach { (value, label) ->
                                        FilterChip(
                                            shape == value,
                                            {
                                                shape = value
                                                zoom = 1f
                                                centerX = .5f
                                                centerY = .5f
                                            },
                                            label = { Text(label) },
                                            enabled = !busy,
                                        )
                                    }
                            }
                        val kept = crop.pixels(picture.width, picture.height)
                        Text(
                            ui(
                                R.string.image_editor_kept_size,
                                (kept?.width ?: picture.width.toUInt()).toString(),
                                (kept?.height ?: picture.height.toUInt()).toString(),
                            ),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        if (error.isNotBlank()) SettingsError(error)
                        Spacer(Modifier.height(8.dp))
                    }
                    if (busy)
                        LinearProgressIndicator(
                            Modifier.fillMaxWidth().testTag("media-editor-saving")
                        )
                    Row(
                        Modifier.fillMaxWidth().padding(16.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        OutlinedButton(
                            enabled = !busy,
                            onClick = onDismiss,
                            modifier = Modifier.heightIn(min = 48.dp),
                        ) {
                            Text(ui(R.string.cancel))
                        }
                        Button(
                            enabled = !busy && canSave,
                            modifier =
                                Modifier.weight(1f)
                                    .heightIn(min = 48.dp)
                                    .testTag("save-media-edit"),
                            onClick = {
                                busy = true
                                error = ""
                                coroutines.launch {
                                    try {
                                        onApply(crop.pixels(picture.width, picture.height))
                                        onDismiss()
                                    } catch (cancellation: CancellationException) {
                                        throw cancellation
                                    } catch (_: Exception) {
                                        error = ui(R.string.couldn_t_save_this_image)
                                    } finally {
                                        busy = false
                                    }
                                }
                            },
                        ) {
                            Text(if (busy) ui(R.string.saving) else saveLabel ?: ui(R.string.save))
                        }
                    }
                }
            }
        }
    }
}
