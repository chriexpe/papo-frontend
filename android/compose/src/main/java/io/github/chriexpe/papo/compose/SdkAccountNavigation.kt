package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiTimelineOpen

internal class ServerAddressSubmission(val address: String)

internal enum class AccountDestination {
    ACCOUNT,
    SERVERS,
    DIRECT,
    NOTIFICATIONS,
}

/** One in-memory intent retains its exact source; the shell owns the transferred session. */
internal class ConversationNavigation(
    val session: FfiSession,
    val channelId: String,
    val target: FfiTimelineOpen?,
)
