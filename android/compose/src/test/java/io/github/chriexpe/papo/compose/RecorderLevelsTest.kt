package io.github.chriexpe.papo.compose

import org.junit.Assert.assertEquals
import org.junit.Test

class RecorderLevelsTest {
    @Test
    fun a_bar_fills_from_the_floor_to_full_scale() {
        assertEquals(0f, levelShare(-127), 0f)
        assertEquals(0f, levelShare(-60), 0f)
        assertEquals(.5f, levelShare(-30), 1e-6f)
        assertEquals(1f, levelShare(0), 0f)
    }
}
