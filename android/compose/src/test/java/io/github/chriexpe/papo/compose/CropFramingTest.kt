package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiCropRect
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CropFramingTest {
    private fun FfiCropRect.inside(width: Int, height: Int) =
        this.width > 0u &&
            this.height > 0u &&
            x + this.width <= width.toUInt() &&
            y + this.height <= height.toUInt()

    @Test
    fun the_whole_picture_sends_no_crop() {
        val frame = cropFrame(1200, 800, 1200f / 800, 1f, .5f, .5f)

        assertNull(frame.pixels(1200, 800))
    }

    @Test
    fun a_square_photo_from_a_wide_picture_is_its_centred_square() {
        val rect = cropFrame(4000, 3000, 1f, 1f, .5f, .5f).pixels(4000, 3000)!!

        assertEquals(FfiCropRect(500u, 0u, 3000u, 3000u), rect)
    }

    @Test
    fun a_banner_from_a_square_picture_keeps_three_to_one_inside_it() {
        val rect = cropFrame(1000, 1000, 3f, 1f, .5f, .9f).pixels(1000, 1000)!!

        assertEquals(1000u, rect.width)
        assertEquals(333u, rect.height)
        assertTrue(rect.inside(1000, 1000))
    }

    @Test
    fun a_zoomed_corner_crop_never_passes_the_picture_by_a_rounding() {
        for (zoom in listOf(1f, 1.7f, 3.3f, 6f, 9f)) {
            for (center in listOf(-1f, 0f, .999f, 1f, 2f)) {
                val rect = cropFrame(1001, 667, 1f, zoom, center, center).pixels(1001, 667)!!

                assertTrue("$zoom $center $rect", rect.inside(1001, 667))
            }
        }
    }

    @Test
    fun a_picture_reopened_on_its_crop_gives_the_same_crop() {
        val chosen = cropFrame(3000, 2000, 16f / 9, 2.5f, .3f, .7f).pixels(3000, 2000)!!

        val framing = reopenedFraming(chosen, 3000, 2000)
        val again =
            cropFrame(
                    3000,
                    2000,
                    framing.shape.aspect!!,
                    framing.zoom,
                    framing.centerX,
                    framing.centerY,
                )
                .pixels(3000, 2000)!!

        assertEquals(FrameShape.Wide, framing.shape)
        assertTrue(abs(again.x.toInt() - chosen.x.toInt()) <= 1)
        assertTrue(abs(again.y.toInt() - chosen.y.toInt()) <= 1)
        assertTrue(abs(again.width.toInt() - chosen.width.toInt()) <= 1)
        assertTrue(abs(again.height.toInt() - chosen.height.toInt()) <= 1)
    }

    @Test
    fun no_crop_reopens_the_whole_picture_in_its_own_shape() {
        assertEquals(Framing(FrameShape.Original, 1f, .5f, .5f), reopenedFraming(null, 640, 480))
    }
}
