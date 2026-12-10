package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import com.papo.sdk.generated.FfiMessage
import com.papo.sdk.generated.FfiPins
import com.papo.sdk.generated.FfiPinsEvent
import com.papo.sdk.generated.FfiPinsState
import kotlin.coroutines.cancellation.CancellationException

/**
 * A conversation's pinned messages, as the SDK's shared pin capability publishes them. [known] is
 * false until the SDK knows the list, so a message's pin state stays unknown rather than "not
 * pinned" until then.
 */
@Stable
internal class ConversationPins {
    var known by mutableStateOf(false)
        private set

    var messages by mutableStateOf<List<FfiMessage>>(emptyList())
        private set

    var ids by mutableStateOf<Set<String>>(emptySet())
        private set

    /** The SDK could not open or keep the pin list; [retry] asks again. */
    var failed by mutableStateOf(false)
        internal set

    internal var attempt by mutableStateOf(0)
        private set

    fun retry() {
        failed = false
        attempt++
    }

    /** Whether [messageId] is pinned; null while the list is unknown. */
    fun pinned(messageId: String): Boolean? = if (known) messageId in ids else null

    fun apply(state: FfiPinsState) {
        when (state) {
            FfiPinsState.Unknown -> known = false
            is FfiPinsState.Known -> {
                messages = state.messages
                ids = state.messages.mapNotNull { it.snapshot().id }.toSet()
                known = true
            }
        }
    }
}

/** Observes [channelId]'s pins while the conversation is shown; released when it leaves. */
@Composable
internal fun rememberConversationPins(scope: AccountScope, channelId: String): ConversationPins {
    val pins = remember(scope, channelId) { ConversationPins() }
    LaunchedEffect(pins, pins.attempt) {
        var capability: FfiPins? = null
        try {
            val opened = scope.session.openPins(channelId)
            capability = opened
            val subscription = opened.subscribe()
            try {
                pins.apply(subscription.snapshot())
                while (true) {
                    when (val event = subscription.next() ?: break) {
                        is FfiPinsEvent.Update -> pins.apply(event.state)
                        is FfiPinsEvent.Closed -> break
                    }
                }
            } finally {
                subscription.cancel()
            }
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            // Pins stay unknown (no pin change is offered) until Retry.
            pins.failed = true
        } finally {
            capability?.release()
        }
    }
    return pins
}
