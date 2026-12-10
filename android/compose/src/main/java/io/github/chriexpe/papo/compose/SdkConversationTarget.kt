package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiChannelBadges
import com.papo.sdk.generated.FfiChannelItem
import com.papo.sdk.generated.FfiDirectMessageItem
import com.papo.sdk.generated.displayName

/** Native route presentation retains the original SDK row; it creates no channel or DM facts. */
internal sealed interface SdkConversationTarget {
    val id: String
    val title: String
    val topic: String
    val isDirect: Boolean
    val badges: FfiChannelBadges?

    data class Channel(val item: FfiChannelItem) : SdkConversationTarget {
        override val id: String
            get() = item.id

        override val title: String
            get() = item.name.orEmpty()

        override val topic: String
            get() = item.topic.orEmpty()

        override val isDirect: Boolean
            get() = false

        override val badges: FfiChannelBadges?
            get() = item.badges
    }

    data class Direct(
        val item: FfiDirectMessageItem,
        override val badges: FfiChannelBadges? = null,
    ) : SdkConversationTarget {
        override val id: String
            get() = item.channelId

        override val title: String
            get() = displayName(item.nickname, item.username).orEmpty()

        override val topic: String
            get() = ""

        override val isDirect: Boolean
            get() = true
    }
}
