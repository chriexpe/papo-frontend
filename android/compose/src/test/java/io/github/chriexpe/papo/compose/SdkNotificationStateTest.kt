package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiChannelMute
import com.papo.sdk.generated.FfiChronologicalPoint
import java.time.Instant
import org.junit.Assert.*
import org.junit.Test

class SdkNotificationStateTest {
    private class Item : AutoCloseable {
        var closed = false

        override fun close() {
            closed = true
        }
    }

    @Test
    fun staleTapCannotConsumeAReplacementUnderTheSameNativeTag() {
        val items = SdkNotificationItems<Item>()
        val old = Item()
        val current = Item()
        assertNull(items.posted("message", "old", old))
        items.posted("message", "current", current)?.close()
        assertTrue(old.closed)
        assertNull(items.take("old"))
        assertFalse(current.closed)
        assertSame(current, items.take("current"))
        assertNull(items.take("current"))
    }

    @Test
    fun sourceValidationCannotRetireAnItemReplacedDuringThatValidation() {
        val items = SdkNotificationItems<Item>()
        val old = Item()
        val current = Item()
        items.posted("message", "old", old)
        val removed = items.removeWhere {
            items.posted("message", "current", current)?.close()
            true
        }
        assertTrue(removed.isEmpty())
        assertSame(current, items.take("current"))
        assertTrue(old.closed)
        assertFalse(current.closed)
    }

    @Test
    fun trayPruningChecksTheTokenAsWellAsTheNativeTag() {
        val items = SdkNotificationItems<Item>()
        val current = Item()
        items.posted("message", "current", current)
        assertEquals(listOf(current), items.prune(mapOf("message" to "old")))
        assertNull(items.take("current"))
    }

    @Test
    fun messageCursorRetainsNegativeMicrosecondsAndItsActualMessageId() {
        val cursor = sdkNotificationCursor(FfiChronologicalPoint(-1L, "original-message"))
        assertEquals("original-message", cursor.id)
        assertEquals(Instant.ofEpochSecond(-1L, 999_999_000L), Instant.parse(cursor.createdAt))
        assertNotEquals(Instant.EPOCH, Instant.parse(cursor.createdAt))
    }

    @Test
    fun muteDurationPreservesUnitsAndRejectsAnOverflowInsteadOfWrapping() {
        assertEquals(FfiChannelMute.Until(900_000_007L), sdkMuteDeadline(7L, 900_000L))
        assertEquals(FfiChannelMute.Indefinite, sdkMuteDeadline(7L, Long.MAX_VALUE))
        assertThrows(ArithmeticException::class.java) { sdkMuteDeadline(Long.MAX_VALUE, 1L) }
        assertThrows(ArithmeticException::class.java) { sdkMuteDeadline(0L, Long.MAX_VALUE - 1L) }
    }

    @Test
    fun missingInboxDateRemainsUnknownAndValidDatesRetainBackendPrecision() {
        assertNull(sdkInboxTime(null))
        assertNull(sdkInboxTime("not-a-timestamp"))
        assertEquals(
            Instant.ofEpochSecond(0L, 123_456_000L),
            sdkInboxTime("1970-01-01T00:00:00.123456Z"),
        )
    }
}
