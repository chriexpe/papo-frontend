package io.github.chriexpe.papo.compose

import org.junit.Assert.assertEquals
import org.junit.Test

class ConversationViewportTest {
    @Test
    fun prefetchedAndBarelyExposedMessagesDoNotReceiveReadCredit() {
        val rows =
            listOf(
                MeasuredMessage("above", -100, 80),
                MeasuredMessage("sliver", -79, 80),
                MeasuredMessage("visible", 80, 100),
                MeasuredMessage("below", 400, 80),
            )
        assertEquals(listOf("visible"), visibleMessages(rows, 300, 48))
    }

    @Test
    fun shortRowsNeedHalfTheirHeightAndTallRowsNeedFortyEightPixels() {
        val rows =
            listOf(
                MeasuredMessage("short", -20, 40),
                MeasuredMessage("tall", 252, 900),
                MeasuredMessage("notEnough", 253, 900),
            )
        assertEquals(listOf("short", "tall"), visibleMessages(rows, 300, 48))
    }

    @Test
    fun anUnmeasuredViewportCreditsNothing() {
        assertEquals(
            emptyList<String>(),
            visibleMessages(listOf(MeasuredMessage("message", 0, 90)), 0, 48),
        )
    }
}
