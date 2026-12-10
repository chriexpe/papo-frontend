package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.*
import com.papo.sdk.generated.*
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.cancel

/** Surface work stops with its view and remains a child of the exact session during cleanup. */
@Composable
internal fun rememberSdkSurfaceScope(owner: SdkSessionOwner): CoroutineScope {
    val scope = remember(owner) { owner.childScope() }
    DisposableEffect(scope) { onDispose { scope.cancel() } }
    return scope
}

@Composable
internal fun rememberConversationCapabilities(
    owner: SdkSessionOwner,
    channelId: String,
): State<FfiCapabilityView?> {
    val state = remember(owner, channelId) { mutableStateOf<FfiCapabilityView?>(null) }
    val source =
        remember(owner, channelId) {
            sdkObservation(
                open = { owner.session.observeCapabilities(channelId) },
                initial = { it.snapshot() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(owner, source, onFailure = { state.value = null }) { state.value = it }
    return state
}

@Composable
internal fun rememberConversationConnection(owner: SdkSessionOwner): State<FfiConnectionStatus?> {
    val state = remember(owner) { mutableStateOf<FfiConnectionStatus?>(null) }
    val source =
        remember(owner) {
            sdkObservation(
                open = { owner.session.observeConnection() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(owner, source, onFailure = { state.value = null }) { state.value = it }
    return state
}

@Composable
internal fun rememberConversationTyping(
    owner: SdkSessionOwner,
    channelId: String,
): State<List<FfiTypingItem>> {
    val state = remember(owner, channelId) { mutableStateOf(emptyList<FfiTypingItem>()) }
    val source =
        remember(owner) {
            sdkObservation(
                open = { owner.session.observeActivity() },
                initial = { it.snapshot() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(owner, source, onFailure = { state.value = emptyList() }) { snapshot ->
        snapshot.use {
            state.value =
                it.view(emptyList())
                    .typing
                    .firstOrNull { it.channelId == channelId }
                    ?.people
                    .orEmpty()
        }
    }
    return state
}

/**
 * Upload progress is a small overlay; canonical/local-echo rows still come only from TimelineState.
 */
@Composable
internal fun rememberConversationOutgoing(
    owner: SdkSessionOwner,
    onFailure: () -> Unit,
): OutgoingState {
    val state = remember(owner) { OutgoingState() }
    val outgoing = remember(owner) { owner.session.outgoing() }
    val source = remember(outgoing) { outgoing.deliveries() }
    SdkSessionObservation(owner, source, onFailure = { onFailure() }) { state.apply(it) }
    DisposableEffect(state, outgoing) {
        onDispose {
            state.close()
            outgoing.close()
        }
    }
    return state
}
