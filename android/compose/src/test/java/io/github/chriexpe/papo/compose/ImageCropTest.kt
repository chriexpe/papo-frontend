package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiCropRect
import org.junit.Assert.*
import org.junit.Test

class ImageCropTest {
    @Test
    fun rightHandSquareSelectsTheSameOrientedPixelsAsThePreview() {
        assertEquals(FfiCropRect(200u, 0u, 200u, 200u), imageCrop(400, 200, 1f, 1f, 1f, .5f))
    }

    @Test
    fun panAndZoomStayInsideWideTallAndSinglePixelOriginals() {
        for ((width, height) in listOf(400 to 200, 200 to 400, 1 to 1)) {
            for (aspect in listOf(1f, 3f, width.toFloat() / height)) {
                for (zoom in listOf(1f, 3f, 6f, 30f)) {
                    for (center in listOf(-2f, .5f, 2f)) {
                        val crop = imageCrop(width, height, aspect, zoom, center, center)
                        assertTrue(crop.width >= 1u && crop.height >= 1u)
                        assertTrue(crop.x + crop.width <= width.toUInt())
                        assertTrue(crop.y + crop.height <= height.toUInt())
                    }
                }
            }
        }
    }

    @Test
    fun reopeningAnExactPixelCropRestoresItsCenterAndUnrestrictedZoom() {
        val crop = FfiCropRect(317u, 103u, 17u, 29u)
        val zoom = imageCropZoom(1001, 801, crop)
        assertTrue(zoom > 6f)
        assertEquals(
            crop,
            imageCrop(1001, 801, 17f / 29, zoom, crop.centerX(1001), crop.centerY(801)),
        )
    }
}
