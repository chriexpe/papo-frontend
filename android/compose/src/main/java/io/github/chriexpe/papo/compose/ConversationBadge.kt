package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiChannelBadges
import com.papo.sdk.generated.FfiUnreadCount

/**
 * What a conversation's badge shows, from the SDK's evidence without inventing any (adopted from
 * desktop's `badges.rs`): unknown unread shows nothing, and a count the SDK gives only as a lower
 * bound shows as "n+".
 */
internal sealed interface ConversationBadge {
    /** Read, or not known to be unread. */
    data object Nothing : ConversationBadge

    /** Unread, with no mention of the person. */
    data object Unread : ConversationBadge

    /** Mentions of the person; implies unread. */
    data class Mentions(val count: ULong, val atLeast: Boolean) : ConversationBadge

    val unread: Boolean
        get() = this != Nothing

    /** The number a badge spells out, capped at "99+". */
    val label: String?
        get() =
            (this as? Mentions)?.let {
                when {
                    it.count > MAX_SHOWN_COUNT -> "$MAX_SHOWN_COUNT+"
                    it.atLeast -> "${it.count}+"
                    else -> it.count.toString()
                }
            }

    companion object {
        private const val MAX_SHOWN_COUNT = 99uL

        fun of(badges: FfiChannelBadges?): ConversationBadge {
            badges ?: return Nothing
            val mentions =
                when (val count = badges.mentionCount) {
                    is FfiUnreadCount.Exact -> Mentions(count.count, atLeast = false)
                    is FfiUnreadCount.AtLeast -> Mentions(count.count, atLeast = true)
                }
            return when {
                mentions.count > 0uL -> mentions
                badges.hasUnread == true -> Unread
                else -> Nothing
            }
        }
    }
}
