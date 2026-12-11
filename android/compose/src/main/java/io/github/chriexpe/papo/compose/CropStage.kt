package io.github.chriexpe.papo.compose

import android.net.Uri
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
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
import coil3.compose.AsyncImage
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * The framing area: the picture moved and scaled under a fixed frame, the outside dimmed, and for a
 * banner the profile photo where cards show it. [onGesture] gets each drag or pinch with the frame
 * it happened over.
 */
@Composable
internal fun CropStage(
    picture: EditorPicture,
    use: ImageUse,
    aspect: Float,
    crop: CropFrame,
    busy: Boolean,
    zoom: Float,
    update: (Float, Float, Float) -> Unit,
    onGesture: (centroid: Offset, pan: Offset, scale: Float, frame: Rect) -> Unit,
) {
    var size by remember { mutableStateOf(IntSize.Zero) }
    val frame =
        remember(size, aspect) {
            val width = min(size.width - 32f, size.height * aspect - 32f * aspect).coerceAtLeast(1f)
            val height = width / aspect
            Rect(
                (size.width - width) / 2,
                (size.height - height) / 2,
                (size.width + width) / 2,
                (size.height + height) / 2,
            )
        }
    val radius =
        when (use) {
            ImageUse.Avatar,
            ImageUse.WebhookImage -> min(frame.width, frame.height) / 2
            ImageUse.ServerImage -> frame.width * .28f
            else -> 16f
        }
    val centerX = crop.x + crop.width / 2
    val centerY = crop.y + crop.height / 2
    val gesture by rememberUpdatedState(onGesture)
    Box(
        Modifier.fillMaxWidth()
            .height(340.dp)
            .clip(RoundedCornerShape(20.dp))
            .background(Color(0xFF111114))
            .onSizeChanged { size = it }
            .testTag("media-crop-area")
            .semantics {
                contentDescription = ui(R.string.crop_preview_drag_to_reposition_pinch_to_zoom)
                customActions =
                    listOf(
                        CustomAccessibilityAction(ui(R.string.zoom_in)) {
                            update(zoom + .25f, centerX, centerY)
                            true
                        },
                        CustomAccessibilityAction(ui(R.string.zoom_out)) {
                            update(zoom - .25f, centerX, centerY)
                            true
                        },
                        CustomAccessibilityAction(ui(R.string.move_crop_left)) {
                            update(zoom, centerX - .05f, centerY)
                            true
                        },
                        CustomAccessibilityAction(ui(R.string.move_crop_right)) {
                            update(zoom, centerX + .05f, centerY)
                            true
                        },
                        CustomAccessibilityAction(ui(R.string.move_crop_up)) {
                            update(zoom, centerX, centerY - .05f)
                            true
                        },
                        CustomAccessibilityAction(ui(R.string.move_crop_down)) {
                            update(zoom, centerX, centerY + .05f)
                            true
                        },
                    )
            }
            .pointerInput(picture.staged, aspect, size, busy) {
                if (!busy)
                    detectTransformGestures { centroid, pan, scale, _ ->
                        gesture(centroid, pan, scale, frame)
                    }
            }
    ) {
        if (size.width > 0) CroppedPicture(picture.preview, crop, Modifier.fillMaxSize(), frame)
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
        val scope = LocalAccountScope.current
        if (use == ImageUse.Banner && size.width > 0 && scope != null) {
            val density = LocalDensity.current
            val me = scope.account.userId
            UserAvatar(
                me,
                scope.memberName(me).orEmpty(),
                Modifier.offset {
                        IntOffset(
                            (frame.left + frame.width * 16 / 300).roundToInt(),
                            (frame.bottom - frame.width * 44 / 300).roundToInt(),
                        )
                    }
                    .size(with(density) { (frame.width * 80 / 300).toDp() }),
            )
        }
    }
}

/**
 * The part [crop] of the picture at [preview], drawn into [frame]. Without a frame the part covers
 * the box, its proportions kept, as a cropped thumbnail does; that needs the picture's own
 * [pictureAspect] (width over height). The picture is laid out over the box, then scaled and moved
 * so the part fills the frame.
 */
@Composable
internal fun CroppedPicture(
    preview: Uri,
    crop: CropFrame,
    modifier: Modifier = Modifier,
    frame: Rect? = null,
    pictureAspect: Float = 1f,
) {
    val context = LocalContext.current
    var size by remember { mutableStateOf(IntSize.Zero) }
    Box(modifier.onSizeChanged { size = it }.clip(RoundedCornerShape(1.dp))) {
        val target = frame ?: coverFrame(size, crop.width / crop.height * pictureAspect)
        if (size.width > 0 && size.height > 0)
            AsyncImage(
                preview,
                null,
                imageLoader = MediaImages.loader(context),
                modifier =
                    Modifier.fillMaxSize().graphicsLayer {
                        scaleX = target.width / size.width / crop.width
                        scaleY = target.height / size.height / crop.height
                        translationX =
                            (.5f - crop.x - crop.width / 2) * target.width / crop.width +
                                target.center.x - size.width / 2
                        translationY =
                            (.5f - crop.y - crop.height / 2) * target.height / crop.height +
                                target.center.y - size.height / 2
                    },
                contentScale = ContentScale.FillBounds,
            )
    }
}

/** The rect of proportions [aspect] that covers a box of [size], centred on it. */
private fun coverFrame(size: IntSize, aspect: Float): Rect {
    val boxWidth = size.width.toFloat()
    val boxHeight = size.height.toFloat()
    if (boxHeight <= 0f || !aspect.isFinite() || aspect <= 0f) {
        return Rect(0f, 0f, boxWidth, boxHeight)
    }
    val wider = aspect > boxWidth / boxHeight
    val width = if (wider) boxHeight * aspect else boxWidth
    val height = if (wider) boxHeight else boxWidth / aspect
    return Rect(
        (boxWidth - width) / 2,
        (boxHeight - height) / 2,
        (boxWidth + width) / 2,
        (boxHeight + height) / 2,
    )
}
