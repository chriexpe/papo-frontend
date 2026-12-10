package io.github.chriexpe.papo.compose

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiCropRect
import kotlin.math.min
import kotlin.math.roundToInt

/** Native preview and gestures use the exact oriented pixel rectangle returned by the form. */
@Composable
internal fun ImageCropPreview(
    source: Any,
    width: Int,
    height: Int,
    quarterTurns: Int,
    purpose: ImageEditPurpose,
    crop: FfiCropRect,
    zoom: Float,
    maxZoom: Float,
    enabled: Boolean,
    update: (Float, Float, Float) -> Unit,
    profilePreview: @Composable (Modifier) -> Unit = {},
) {
    var size by remember { mutableStateOf(IntSize.Zero) }
    val aspect = crop.width.toFloat() / crop.height.toFloat()
    val frame =
        remember(size, aspect) {
            val frameWidth = min(size.width - 32f, (size.height - 32f) * aspect).coerceAtLeast(1f)
            val frameHeight = frameWidth / aspect
            Rect(
                (size.width - frameWidth) / 2,
                (size.height - frameHeight) / 2,
                (size.width + frameWidth) / 2,
                (size.height + frameHeight) / 2,
            )
        }
    val radius =
        when (purpose) {
            ImageEditPurpose.Avatar -> min(frame.width, frame.height) / 2
            ImageEditPurpose.ServerIcon -> frame.width * .28f
            else -> 16f
        }
    val currentCrop by rememberUpdatedState(crop)
    val currentZoom by rememberUpdatedState(zoom)
    val currentFrame by rememberUpdatedState(frame)
    val currentUpdate by rememberUpdatedState(update)
    val sourceWidth = if (quarterTurns % 2 == 0) width else height
    val sourceHeight = if (quarterTurns % 2 == 0) height else width
    Box(
        Modifier.fillMaxWidth()
            .height(340.dp)
            .clip(RoundedCornerShape(20.dp))
            .background(Color(0xFF111114))
            .onSizeChanged { size = it }
            .testTag("media-crop-area")
            .semantics {
                contentDescription = ui(R.string.crop_preview_drag_to_reposition_pinch_to_zoom)
                if (enabled)
                    customActions =
                        listOf(
                            CustomAccessibilityAction(ui(R.string.zoom_in)) {
                                currentUpdate(
                                    (currentZoom + .25f).coerceAtMost(maxZoom),
                                    currentCrop.centerX(width),
                                    currentCrop.centerY(height),
                                )
                                true
                            },
                            CustomAccessibilityAction(ui(R.string.zoom_out)) {
                                currentUpdate(
                                    (currentZoom - .25f).coerceAtLeast(1f),
                                    currentCrop.centerX(width),
                                    currentCrop.centerY(height),
                                )
                                true
                            },
                            CustomAccessibilityAction(ui(R.string.move_crop_left)) {
                                currentUpdate(
                                    currentZoom,
                                    currentCrop.centerX(width) - .05f,
                                    currentCrop.centerY(height),
                                )
                                true
                            },
                            CustomAccessibilityAction(ui(R.string.move_crop_right)) {
                                currentUpdate(
                                    currentZoom,
                                    currentCrop.centerX(width) + .05f,
                                    currentCrop.centerY(height),
                                )
                                true
                            },
                            CustomAccessibilityAction(ui(R.string.move_crop_up)) {
                                currentUpdate(
                                    currentZoom,
                                    currentCrop.centerX(width),
                                    currentCrop.centerY(height) - .05f,
                                )
                                true
                            },
                            CustomAccessibilityAction(ui(R.string.move_crop_down)) {
                                currentUpdate(
                                    currentZoom,
                                    currentCrop.centerX(width),
                                    currentCrop.centerY(height) + .05f,
                                )
                                true
                            },
                        )
            }
            .pointerInput(source, width, height, size, enabled) {
                if (enabled)
                    detectTransformGestures { centroid, pan, scale, _ ->
                        val before = currentCrop
                        val target = currentFrame
                        val oldScale = target.width / before.width.toFloat()
                        val newZoom = (currentZoom * scale).coerceIn(1f, maxZoom)
                        val after =
                            imageCrop(
                                width,
                                height,
                                before.width.toFloat() / before.height.toFloat(),
                                newZoom,
                                before.centerX(width),
                                before.centerY(height),
                            )
                        val newScale = target.width / after.width.toFloat()
                        currentUpdate(
                            newZoom,
                            before.centerX(width) +
                                ((centroid.x - target.center.x) * (1 / oldScale - 1 / newScale) -
                                    pan.x / newScale) / width,
                            before.centerY(height) +
                                ((centroid.y - target.center.y) * (1 / oldScale - 1 / newScale) -
                                    pan.y / newScale) / height,
                        )
                    }
            }
    ) {
        if (size.width > 0)
            CroppedEditorImage(
                source,
                sourceWidth,
                sourceHeight,
                quarterTurns,
                crop,
                Modifier.fillMaxSize(),
                frame,
            )
        Canvas(Modifier.fillMaxSize()) {
            val outside =
                Path().apply {
                    fillType = PathFillType.EvenOdd
                    addRect(Rect(Offset.Zero, this@Canvas.size))
                    addRoundRect(RoundRect(frame, CornerRadius(radius)))
                }
            drawPath(outside, Color.Black.copy(alpha = .58f))
            drawRoundRect(
                Color.White,
                frame.topLeft,
                frame.size,
                CornerRadius(radius),
                style = Stroke(2.dp.toPx()),
            )
        }
        if (purpose == ImageEditPurpose.Banner && size.width > 0) {
            val density = LocalDensity.current
            profilePreview(
                Modifier.offset {
                        IntOffset(
                            (frame.left + frame.width * 16 / 300).roundToInt(),
                            (frame.bottom - frame.width * 44 / 300).roundToInt(),
                        )
                    }
                    .size(with(density) { (frame.width * 80 / 300).toDp() })
            )
        }
    }
}

@Composable
internal fun CroppedEditorImage(
    source: Any,
    sourceWidth: Int,
    sourceHeight: Int,
    quarterTurns: Int,
    crop: FfiCropRect,
    modifier: Modifier = Modifier,
    frame: Rect? = null,
    cover: Boolean = false,
) {
    val context = LocalContext.current
    var size by remember { mutableStateOf(IntSize.Zero) }
    Box(modifier.onSizeChanged { size = it }.clip(RoundedCornerShape(1.dp))) {
        val target = frame ?: Rect(0f, 0f, size.width.toFloat(), size.height.toFloat())
        if (size.width > 0 && size.height > 0) {
            val width = if (quarterTurns % 2 == 0) sourceWidth else sourceHeight
            val height = if (quarterTurns % 2 == 0) sourceHeight else sourceWidth
            val scale =
                if (cover)
                    maxOf(
                        target.width / crop.width.toFloat(),
                        target.height / crop.height.toFloat(),
                    )
                else target.width / crop.width.toFloat()
            ManagedAsyncImage(
                source,
                null,
                MediaImages.loader(context),
                Modifier.fillMaxSize().graphicsLayer {
                    scaleX = scale * sourceWidth / size.width
                    scaleY = scale * sourceHeight / size.height
                    rotationZ = quarterTurns * 90f
                    translationX =
                        target.center.x - size.width / 2f +
                            (width / 2f - crop.x.toFloat() - crop.width.toFloat() / 2) * scale
                    translationY =
                        target.center.y - size.height / 2f +
                            (height / 2f - crop.y.toFloat() - crop.height.toFloat() / 2) * scale
                },
                ContentScale.FillBounds,
                retentionKey = "editor/$source",
            )
        }
    }
}
