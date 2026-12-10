package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.RestartAlt
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.papo.sdk.generated.FfiCropRect
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.hazeSource
import kotlin.math.max
import kotlin.math.roundToInt

/** Native masks and labels only; this enum does not describe output formats or upload limits. */
internal enum class ImageEditPurpose {
    Attachment,
    Avatar,
    Banner,
    ServerIcon,
    Sticker,
}

/** A tentative crop form. Save returns a descriptor; Cancel never changes its original source. */
@Composable
internal fun NativeImageEditor(
    source: Any,
    filename: String,
    sourceWidth: Int,
    sourceHeight: Int,
    purpose: ImageEditPurpose,
    onDismiss: () -> Unit,
    onApply: (FfiCropRect?, String) -> Unit,
    initialCrop: FfiCropRect? = null,
    quarterTurns: Int = 0,
    editable: Boolean = true,
    busy: Boolean = false,
    error: String? = null,
    initialName: String? = null,
    profileName: String = "",
    sourceFormat: String = "",
    sourceBytes: ULong? = null,
    profilePreview: @Composable (Modifier) -> Unit = {},
    applyEnabled: Boolean = true,
) {
    val width = if (quarterTurns % 2 == 0) sourceWidth else sourceHeight
    val height = if (quarterTurns % 2 == 0) sourceHeight else sourceWidth
    val originalAspect = width.toFloat() / height
    val initialAspect = initialCrop?.let { it.width.toFloat() / it.height.toFloat() }
    var mode by
        rememberSaveable(source) {
            mutableStateOf(if (purpose == ImageEditPurpose.Sticker) "square" else "original")
        }
    var changed by rememberSaveable(source) { mutableStateOf(false) }
    val aspect =
        when {
            !editable -> originalAspect
            purpose == ImageEditPurpose.Avatar || purpose == ImageEditPurpose.ServerIcon -> 1f
            purpose == ImageEditPurpose.Banner -> 3f
            !changed && initialAspect != null -> initialAspect
            mode == "square" -> 1f
            mode == "wide" -> 16f / 9
            else -> originalAspect
        }
    val firstCrop =
        remember(source) {
            initialCrop ?: imageCrop(width, height, aspect, 1f, .5f, .5f)
        }
    var cropX by rememberSaveable(source) { mutableIntStateOf(firstCrop.x.toInt()) }
    var cropY by rememberSaveable(source) { mutableIntStateOf(firstCrop.y.toInt()) }
    var cropWidth by rememberSaveable(source) { mutableIntStateOf(firstCrop.width.toInt()) }
    var cropHeight by rememberSaveable(source) { mutableIntStateOf(firstCrop.height.toInt()) }
    val crop = FfiCropRect(cropX.toUInt(), cropY.toUInt(), cropWidth.toUInt(), cropHeight.toUInt())
    val initialZoom = remember(source) { imageCropZoom(width, height, firstCrop) }
    val maxZoom = max(6f, initialZoom)
    var zoom by rememberSaveable(source) { mutableFloatStateOf(initialZoom) }
    var name by
        rememberSaveable(source) {
            mutableStateOf(
                initialName
                    ?: filename
                        .substringBeforeLast('.')
                        .lowercase()
                        .map {
                            if ((it.isLetterOrDigit() && it.code < 128) || it == '_' || it == '-')
                                it
                            else '-'
                        }
                        .joinToString("")
                        .trim('-')
                        .take(32)
                        .ifBlank { "sticker" }
            )
        }
    fun setCrop(value: FfiCropRect) {
        cropX = value.x.toInt()
        cropY = value.y.toInt()
        cropWidth = value.width.toInt()
        cropHeight = value.height.toInt()
    }
    fun update(value: Float, x: Float = crop.centerX(width), y: Float = crop.centerY(height)) {
        zoom = value.coerceIn(1f, maxZoom)
        // Reopening an arbitrary exact rectangle also retains its aspect during pan and zoom.
        setCrop(imageCrop(width, height, crop.width.toFloat() / crop.height.toFloat(), zoom, x, y))
        changed = true
    }
    fun reset(nextMode: String = mode) {
        mode = nextMode
        changed = true
        zoom = 1f
        val nextAspect =
            when {
                purpose == ImageEditPurpose.Avatar || purpose == ImageEditPurpose.ServerIcon -> 1f
                purpose == ImageEditPurpose.Banner -> 3f
                nextMode == "square" -> 1f
                nextMode == "wide" -> 16f / 9
                else -> originalAspect
            }
        setCrop(imageCrop(width, height, nextAspect, zoom, .5f, .5f))
    }
    val title =
        ui(
            when (purpose) {
                ImageEditPurpose.Sticker -> R.string.new_sticker
                ImageEditPurpose.Avatar -> R.string.adjust_profile_photo
                ImageEditPurpose.ServerIcon -> R.string.adjust_server_picture
                ImageEditPurpose.Banner -> R.string.adjust_banner
                ImageEditPurpose.Attachment -> R.string.edit_image
            }
        )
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
                            "$filename · $width × $height",
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        ImageCropPreview(
                            source,
                            width,
                            height,
                            quarterTurns,
                            purpose,
                            crop,
                            zoom,
                            maxZoom,
                            editable && !busy,
                            ::update,
                            profilePreview,
                        )
                        if (editable) {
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
                                    valueRange = 1f..maxZoom,
                                )
                                IconButton(enabled = !busy, onClick = { reset() }) {
                                    Icon(Icons.Outlined.RestartAlt, ui(R.string.reset_crop))
                                }
                            }
                            if (
                                purpose == ImageEditPurpose.Sticker ||
                                    purpose == ImageEditPurpose.Attachment
                            ) {
                                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    val modes =
                                        if (purpose == ImageEditPurpose.Sticker)
                                            listOf(
                                                "square" to uiLabel("Square"),
                                                "original" to ui(R.string.original_shape),
                                            )
                                        else
                                            listOf(
                                                "original" to ui(R.string.original_shape),
                                                "square" to uiLabel("Square"),
                                                "wide" to "16:9",
                                            )
                                    modes.forEach { (value, label) ->
                                        FilterChip(
                                            mode == value && (changed || initialCrop == null),
                                            { reset(value) },
                                            label = { Text(label) },
                                            enabled = !busy,
                                        )
                                    }
                                }
                            }
                        } else Text(ui(R.string.sdk_image_animation_original))
                        if (purpose == ImageEditPurpose.Sticker) {
                            OutlinedTextField(
                                name,
                                { name = it },
                                Modifier.fillMaxWidth().testTag("sticker-name"),
                                label = { Text(ui(R.string.sticker_name)) },
                                prefix = { Text(":") },
                                suffix = { Text(":") },
                                singleLine = true,
                                enabled = !busy,
                                supportingText = { Text(ui(R.string.up_to_32_letters_numbers_or)) },
                            )
                            StickerCropPreview(
                                source,
                                sourceWidth,
                                sourceHeight,
                                quarterTurns,
                                crop,
                                name,
                                profileName,
                                profilePreview,
                            )
                        }
                        Text(
                            imageOutputNote(
                                purpose,
                                width,
                                height,
                                crop,
                                editable,
                                sourceFormat,
                                sourceBytes,
                            ),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        if (error != null) SettingsError(error)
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
                            enabled =
                                !busy &&
                                    applyEnabled &&
                                    (purpose != ImageEditPurpose.Sticker || name.isNotBlank()),
                            modifier =
                                Modifier.weight(1f)
                                    .heightIn(min = 48.dp)
                                    .testTag("save-media-edit"),
                            onClick = {
                                val selected =
                                    when {
                                        !editable -> null
                                        !changed && initialCrop != null -> initialCrop
                                        !changed && purpose == ImageEditPurpose.Attachment -> null
                                        else -> crop
                                    }
                                onApply(selected, name)
                            },
                        ) {
                            Text(
                                if (busy) ui(R.string.saving)
                                else if (purpose == ImageEditPurpose.Sticker)
                                    ui(R.string.save_sticker)
                                else ui(R.string.save)
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun StickerCropPreview(
    source: Any,
    width: Int,
    height: Int,
    quarterTurns: Int,
    crop: FfiCropRect,
    name: String,
    profileName: String,
    profilePreview: @Composable (Modifier) -> Unit,
) {
    val aspect = crop.width.toFloat() / crop.height.toFloat()
    SettingsCard {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(ui(R.string.in_conversation), style = MaterialTheme.typography.labelLarge)
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                profilePreview(Modifier.size(40.dp))
                Column {
                    if (profileName.isNotBlank())
                        Text(profileName, style = MaterialTheme.typography.titleSmall)
                    CroppedEditorImage(
                        source,
                        width,
                        height,
                        quarterTurns,
                        crop,
                        Modifier.width(72.dp).aspectRatio(aspect),
                    )
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(ui(R.string.like_this))
                        CroppedEditorImage(
                            source,
                            width,
                            height,
                            quarterTurns,
                            crop,
                            Modifier.height(22.dp).aspectRatio(aspect),
                        )
                    }
                }
            }
            Text(ui(R.string.in_the_picker), style = MaterialTheme.typography.labelLarge)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                CroppedEditorImage(
                    source,
                    width,
                    height,
                    quarterTurns,
                    crop,
                    Modifier.width(48.dp).aspectRatio(aspect).clip(RoundedCornerShape(10.dp)),
                )
                Text(
                    ":$name:",
                    Modifier.align(Alignment.CenterVertically),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
}
