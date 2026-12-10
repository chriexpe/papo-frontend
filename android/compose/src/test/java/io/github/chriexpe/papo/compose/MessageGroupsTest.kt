package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiExternalAuthor
import java.time.Instant
import java.time.ZoneOffset
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MessageGroupsTest {
    private val noon = Instant.parse("2026-10-21T12:00:00Z").toEpochMilli()

    private fun message(
        id: String,
        atMillis: Long,
        authorId: String = "ana",
        external: FfiExternalAuthor? = null,
    ) =
        MessageItem(
            id = id,
            authorId = authorId,
            author = "",
            personAuthor = external == null,
            external = external,
            avatar = null,
            atMillis = atMillis,
            edited = false,
            blocks = emptyList(),
            source = "",
            hidesText = false,
            replyTo = null,
            replyAuthor = null,
            replyAuthorId = null,
            replyText = "",
            pinned = false,
            mine = false,
            highlightKind = "",
            reactions = emptyList(),
            delivery = null,
            operationId = null,
            operationDelivery = null,
            hasMedia = false,
            message = null,
        )

    @Test
    fun sameAuthorWithinFiveMinutesOnTheSameDayContinues() {
        val first = message("first", noon)
        assertTrue(continues(first, message("second", noon + 1000), ZoneOffset.UTC))
        assertFalse(
            continues(first, message("second", noon + 1000, "someone-else"), ZoneOffset.UTC)
        )
        assertFalse(continues(first, message("second", noon + 300_000), ZoneOffset.UTC))
        val midnight = Instant.parse("2026-10-22T00:00:00Z").toEpochMilli()
        assertFalse(
            continues(
                message("first", midnight - 1000),
                message("second", midnight),
                ZoneOffset.UTC,
            )
        )
    }

    @Test
    fun bridgedAuthorsGroupOnlyWithTheSameExternalIdentity() {
        val one = FfiExternalAuthor("wormhole", "one", "External", null, null)
        val first = message("first", noon, external = one)
        assertTrue(continues(first, message("second", noon + 1000, external = one), ZoneOffset.UTC))
        assertFalse(
            continues(
                first,
                message("second", noon + 1000, external = one.copy(id = "two")),
                ZoneOffset.UTC,
            )
        )
    }
}
