package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*
import java.util.TimeZone
import org.junit.Assert.*
import org.junit.Test

class MessageGroupsTest {
    private fun message(
        created: String,
        author: FfiAuthorIdentity = FfiAuthorIdentity.Person("person"),
    ) =
        FfiMessageView(
            id = "message",
            channelId = "channel",
            authorId = null,
            content = "content",
            createdAt = created,
            editedAt = null,
            replyTo = null,
            webhookId = null,
            author = author,
            avatar = null,
            attachments = null,
            embeds = null,
            reactions = null,
            ownReactions = null,
            hidesText = false,
        )

    @Test
    fun groupingUsesTheLocalDayAndForwardFiveMinuteBoundary() {
        val previous = TimeZone.getDefault()
        try {
            TimeZone.setDefault(TimeZone.getTimeZone("UTC"))
            val first = message("2026-10-24T12:00:00Z")
            assertTrue(sdkMessagesGroup(first, message("2026-10-24T12:04:59Z")))
            assertFalse(sdkMessagesGroup(first, message("2026-10-24T12:05:00Z")))
            assertFalse(sdkMessagesGroup(first, message("2026-10-24T11:59:59Z")))
            val before = message("2026-10-24T23:59:59Z")
            val after = message("2026-10-25T00:00:01Z")
            assertFalse(sdkMessagesGroup(before, after))
            TimeZone.setDefault(TimeZone.getTimeZone("America/Sao_Paulo"))
            assertTrue(sdkMessagesGroup(before, after))
        } finally {
            TimeZone.setDefault(previous)
        }
    }

    @Test
    fun groupingUsesExactAuthorIdentityAndDoesNotReadProgressState() {
        val first = message("2026-10-24T12:00:00Z")
        val second = message("2026-10-24T12:00:01Z")
        assertTrue(sdkMessagesGroup(first, second))
        assertFalse(
            sdkMessagesGroup(first, second.copy(author = FfiAuthorIdentity.Person("other")))
        )
        val external = FfiExternalAuthor("wormhole", "one", "External", null, null)
        val appFirst = first.copy(author = FfiAuthorIdentity.External(external))
        val appSecond = second.copy(author = FfiAuthorIdentity.External(external))
        assertTrue(sdkMessagesGroup(appFirst, appSecond))
        assertFalse(
            sdkMessagesGroup(
                appFirst,
                appSecond.copy(author = FfiAuthorIdentity.External(external.copy(id = "two"))),
            )
        )
        assertFalse(
            sdkMessagesGroup(
                appFirst,
                appSecond.copy(
                    author = FfiAuthorIdentity.External(external.copy(source = "another"))
                ),
            )
        )
        assertFalse(
            sdkMessagesGroup(
                first.copy(author = FfiAuthorIdentity.Unavailable),
                second.copy(author = FfiAuthorIdentity.Unavailable),
            )
        )
        assertFalse(
            sdkMessagesGroup(
                first.copy(author = FfiAuthorIdentity.App, webhookId = "one"),
                second.copy(author = FfiAuthorIdentity.App, webhookId = "two"),
            )
        )
        assertFalse(sdkMessagesGroup(first, second.copy(createdAt = null)))
    }
}
