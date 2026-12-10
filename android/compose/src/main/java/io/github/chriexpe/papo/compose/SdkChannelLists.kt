package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.ChannelState
import com.papo.sdk.DirectMessageState
import com.papo.sdk.badgeSnapshots
import com.papo.sdk.channelDeliveries
import com.papo.sdk.directMessageDeliveries
import com.papo.sdk.generated.FfiChannelBadges
import com.papo.sdk.generated.FfiSessionBadgeSnapshot
import kotlinx.coroutines.flow.onCompletion

/**
 * Two applied SDK lists used by the native list and its selected route, without a server mirror.
 */
internal class SdkChannelLists {
    val channels = ChannelState()
    val direct = DirectMessageState()
    var badges by mutableStateOf<FfiSessionBadgeSnapshot?>(null)

    fun badgeFor(id: String): FfiChannelBadges? =
        badges?.takeIf { it.available }?.channels?.firstOrNull { it.channelId == id }?.badges

    fun resolve(id: String): SdkConversationTarget? =
        channels.rows.items.firstOrNull { it.id == id }?.let(SdkConversationTarget::Channel)
            ?: direct.rows.items
                .firstOrNull { it.channelId == id }
                ?.let { SdkConversationTarget.Direct(it, badgeFor(id)) }

    fun close() {
        channels.close()
        direct.close()
        badges = null
    }
}

@Composable
internal fun rememberSdkChannelLists(
    owner: SdkSessionOwner,
    onFailure: (Exception) -> Unit,
    onEnded: () -> Unit,
): SdkChannelLists {
    val lists = remember(owner) { SdkChannelLists() }
    val ended by rememberUpdatedState(onEnded)
    val channels =
        remember(owner) {
            owner.session.channelDeliveries().onCompletion { cause ->
                if (cause == null) ended()
            }
        }
    val direct = remember(owner) { directMessageDeliveries(listOf(owner.session)) }
    SdkSessionObservation(owner, channels, onFailure, lists.channels::apply)
    SdkSessionObservation(owner, direct, onFailure, lists.direct::apply)
    SdkSessionObservation(
        owner,
        remember(owner) { owner.session.badgeSnapshots() },
        onFailure = {
            lists.badges = null
            onFailure(it)
        },
        apply = { lists.badges = it },
    )
    DisposableEffect(lists) { onDispose { lists.close() } }
    return lists
}
