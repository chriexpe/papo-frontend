package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiCropRect
import kotlin.math.min
import kotlin.math.roundToInt

/** Native gesture geometry in oriented source pixels. Encoding and admission belong to the SDK. */
internal fun imageCrop(
    width: Int,
    height: Int,
    aspect: Float,
    zoom: Float,
    centerX: Float,
    centerY: Float,
): FfiCropRect {
    require(width > 0 && height > 0 && aspect.isFinite() && aspect > 0)
    require(zoom.isFinite() && centerX.isFinite() && centerY.isFinite())
    val cropWidth =
        (min(width.toFloat(), height * aspect) / zoom.coerceAtLeast(1f))
            .roundToInt()
            .coerceIn(1, width)
    val cropHeight = (cropWidth / aspect).roundToInt().coerceIn(1, height)
    val x = (centerX * width - cropWidth / 2f).roundToInt().coerceIn(0, width - cropWidth)
    val y = (centerY * height - cropHeight / 2f).roundToInt().coerceIn(0, height - cropHeight)
    return FfiCropRect(x.toUInt(), y.toUInt(), cropWidth.toUInt(), cropHeight.toUInt())
}

/** An existing pixel rectangle is kept verbatim until the person changes the crop. */
internal fun imageCropZoom(width: Int, height: Int, crop: FfiCropRect): Float =
    (min(width.toFloat(), height * crop.width.toFloat() / crop.height.toFloat()) /
            crop.width.toFloat())
        .coerceAtLeast(1f)

internal fun FfiCropRect.centerX(width: Int): Float =
    (x.toFloat() + this.width.toFloat() / 2) / width

internal fun FfiCropRect.centerY(height: Int): Float =
    (y.toFloat() + this.height.toFloat() / 2) / height
