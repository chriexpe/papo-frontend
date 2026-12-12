package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiChannelBadges
import com.papo.sdk.generated.FfiChannelItem
import com.papo.sdk.generated.FfiChannelKind
import com.papo.sdk.generated.FfiUnreadCount
import org.junit.Assert.assertEquals
import org.junit.Test

class ChannelListTest {
    private fun channel(
        id: String,
        kind: FfiChannelKind = FfiChannelKind.TEXT,
        parent: String? = null,
    ) = FfiChannelItem(id, id, kind, null, parent, null, null, null, null, null)

    @Test
    fun categoriesKeepTheirChannelsWithoutResortingTheBackendOrder() {
        val rows =
            listOf(
                channel("general"),
                channel("b-chat", parent = "b"),
                channel("a", FfiChannelKind.CATEGORY),
                channel("a-voice", FfiChannelKind.VOICE, parent = "a"),
                channel("b", FfiChannelKind.CATEGORY),
                channel("a-chat", parent = "a"),
                channel("orphan", parent = "missing"),
            )
        assertEquals(
            listOf("general", "a", "a-voice", "a-chat", "b", "b-chat", "orphan"),
            channelLayout(rows).map { it.id },
        )
    }

    @Test
    fun badgesShowOnlyWhatTheSdkKnows() {
        fun badges(unread: Boolean?, count: FfiUnreadCount) = FfiChannelBadges(unread, count, false)
        assertEquals(ConversationBadge.Nothing, ConversationBadge.of(null))
        assertEquals(
            ConversationBadge.Nothing,
            ConversationBadge.of(badges(null, FfiUnreadCount.Exact(0uL))),
        )
        assertEquals(
            ConversationBadge.Unread,
            ConversationBadge.of(badges(true, FfiUnreadCount.AtLeast(0uL))),
        )
        assertEquals("3+", ConversationBadge.of(badges(true, FfiUnreadCount.AtLeast(3uL))).label)
        assertEquals("99+", ConversationBadge.of(badges(true, FfiUnreadCount.Exact(120uL))).label)
        assertEquals("7", ConversationBadge.of(badges(null, FfiUnreadCount.Exact(7uL))).label)
    }
}
