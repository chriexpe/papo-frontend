package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiCropRect
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.roundToInt

/*
 * The image editor's framing: the part of a picture kept, as fractions while framing and in the
 * picture's pixels for the SDK, which does the cutting. Drawing it is the editor's.
 */

/** The part of the picture kept, in fractions (0 to 1) of its displayed width and height. */
internal data class CropFrame(val x: Float, val y: Float, val width: Float, val height: Float) {
    /**
     * The same part in the picture's pixels, for the SDK; none when it is the whole picture. The
     * edges are rounded, then the sides taken between them, so the part never passes the picture by
     * a rounding (desktop's rule).
     */
    fun pixels(pictureWidth: Int, pictureHeight: Int): FfiCropRect? {
        val left = (x * pictureWidth).coerceIn(0f, pictureWidth.toFloat()).roundToInt()
        val top = (y * pictureHeight).coerceIn(0f, pictureHeight.toFloat()).roundToInt()
        val right = ((x + width) * pictureWidth).coerceAtMost(pictureWidth.toFloat()).roundToInt()
        val bottom =
            ((y + height) * pictureHeight).coerceAtMost(pictureHeight.toFloat()).roundToInt()
        val rect =
            FfiCropRect(
                left.toUInt(),
                top.toUInt(),
                (right - left).coerceAtLeast(1).toUInt(),
                (bottom - top).coerceAtLeast(1).toUInt(),
            )
        val whole = left == 0 && top == 0 && right >= pictureWidth && bottom >= pictureHeight
        return if (whole) null else rect
    }

    companion object {
        /** A crop the SDK holds, back in fractions; the whole picture for none. */
        fun of(rect: FfiCropRect?, pictureWidth: Int, pictureHeight: Int): CropFrame =
            if (rect == null) CropFrame(0f, 0f, 1f, 1f)
            else
                CropFrame(
                    rect.x.toFloat() / pictureWidth,
                    rect.y.toFloat() / pictureHeight,
                    rect.width.toFloat() / pictureWidth,
                    rect.height.toFloat() / pictureHeight,
                )
    }
}

/** The largest zoom the editor allows. */
internal const val MOST_ZOOM = 6f

/**
 * The part kept for a frame of [aspect] (width over height, in pixels) over a picture of [width] ×
 * [height], zoomed by [zoom] (1 to 6) around a centre given in fractions. The centre is held so the
 * part stays inside the picture.
 */
internal fun cropFrame(
    width: Int,
    height: Int,
    aspect: Float,
    zoom: Float,
    centerX: Float,
    centerY: Float,
): CropFrame {
    require(width > 0 && height > 0 && aspect.isFinite() && aspect > 0)
    val cropWidth = min(1f, height.toFloat() * aspect / width) / zoom.coerceIn(1f, MOST_ZOOM)
    val cropHeight = (cropWidth * width / (aspect * height)).coerceAtMost(1f)
    val x = centerX.coerceIn(cropWidth / 2, 1 - cropWidth / 2) - cropWidth / 2
    val y = centerY.coerceIn(cropHeight / 2, 1 - cropHeight / 2) - cropHeight / 2
    return CropFrame(x, y, cropWidth, cropHeight)
}

/** An attachment's frame shape, as its chips name it. */
internal enum class FrameShape(val aspect: Float?) {
    Original(null),
    Square(1f),
    Wide(16f / 9),
}

/** Where an editor opens: the shape, zoom and centre that give back a crop already chosen. */
internal data class Framing(
    val shape: FrameShape,
    val zoom: Float,
    val centerX: Float,
    val centerY: Float,
)

/**
 * The framing that reopens [rect] on a picture of [width] × [height]: the attachment shape nearest
 * its proportions, the zoom of its width, and its centre. None reopens the whole picture.
 */
internal fun reopenedFraming(rect: FfiCropRect?, width: Int, height: Int): Framing {
    val crop = CropFrame.of(rect, width, height)
    if (rect == null) return Framing(FrameShape.Original, 1f, .5f, .5f)
    val proportion = rect.width.toFloat() / rect.height.toFloat()
    val shape =
        FrameShape.entries.minBy { shape ->
            abs((shape.aspect ?: (width.toFloat() / height)) - proportion)
        }
    val aspect = shape.aspect ?: (width.toFloat() / height)
    val widest = cropFrame(width, height, aspect, 1f, .5f, .5f).width
    return Framing(
        shape,
        (widest / crop.width).coerceIn(1f, MOST_ZOOM),
        crop.x + crop.width / 2,
        crop.y + crop.height / 2,
    )
}
