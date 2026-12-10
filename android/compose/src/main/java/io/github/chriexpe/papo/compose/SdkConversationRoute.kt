package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiTimelineOpen

/** A native screen's original route intent; it never resolves another session by account id. */
internal class SdkConversationRoute(
    private val current: () -> Boolean,
    private val resolved: (SdkConversationTarget, FfiTimelineOpen?) -> Unit,
    private val identified: (String, FfiTimelineOpen?) -> Unit,
) {
    fun isCurrent(): Boolean = current()

    fun open(target: SdkConversationTarget, opening: FfiTimelineOpen? = null): Boolean {
        if (!current()) return false
        resolved(target, opening)
        return true
    }

    /** The shared operation's actual channel id waits for this owner's existing list projection. */
    fun openId(channelId: String, opening: FfiTimelineOpen? = null): Boolean {
        if (!current()) return false
        identified(channelId, opening)
        return true
    }
}

internal fun SdkShellNavigation.route(original: SdkSessionOwner): SdkConversationRoute {
    val intent = entryEpoch
    return SdkConversationRoute(
        current = {
            intent == entryEpoch &&
                owner === original &&
                !original.isRetiring &&
                !original.session.isClosed()
        },
        resolved = ::open,
        identified = { channelId, opening -> openIdentified(original, channelId, opening) },
    )
}

/** Notification actions are already bound to their original source; cold intents use the inbox. */
internal fun SdkShellNavigation.openNotification(intent: SdkNotificationIntent) {
    entry.abandon()
    when (intent) {
        SdkNotificationIntent.Inbox -> selectTab("GlobalNotifications")
        is SdkNotificationIntent.Posted -> {
            try {
                val opening = intent.action.use { it.resolve() }
                if (opening == null) {
                    error = ui(R.string.sdk_notification_open_failed)
                    return
                }
                selectTab("Chats")
                openTransferred(opening.session, opening.conversation, opening.opening)
            } catch (_: Exception) {
                error = ui(R.string.sdk_notification_open_failed)
            }
        }
    }
}
