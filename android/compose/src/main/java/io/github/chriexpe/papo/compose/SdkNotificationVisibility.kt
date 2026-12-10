package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.connectionStates
import kotlinx.coroutines.flow.combine

/** Native window visibility only; the SDK decides suppression and never treats this as a read. */
@Composable
internal fun SdkNotificationVisibility(
    owner: SdkSessionOwner,
    channelId: String,
    visible: Boolean,
) {
    val state =
        viewModel(owner, "sdk-notification-visibility") { SdkNotificationVisibilityState(owner) }
    val token = remember(owner, channelId) { Any() }
    val wanted by rememberUpdatedState(visible)
    val window = LocalWindowInfo.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(state, token, lifecycle, window) {
        lifecycle.currentStateFlow
            .combine(snapshotFlow { wanted && window.isWindowFocused }) { current, showing ->
                current.isAtLeast(Lifecycle.State.RESUMED) && showing
            }
            .collect { showing -> state.show(token, channelId.takeIf { showing }) }
    }
    SdkSessionObservation(
        owner,
        remember(owner) { owner.session.connectionStates() },
        onFailure = { state.clear(token) },
        apply = { state.reapply(token) },
    )
    DisposableEffect(state, token) { onDispose { state.clear(token) } }
}

/** Only the latest mounted native window may clear its shared session's visibility. */
private class SdkNotificationVisibilityState(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    private var token: Any? = null
    private var channel: String? = null
    private val retirement = owner.beforeClose { publish(null) }

    fun show(source: Any, value: String?) {
        if (owner.isRetiring) return
        token = source
        channel = value
        publish(value)
    }

    fun reapply(source: Any) {
        if (token === source && !owner.isRetiring) publish(channel)
    }

    fun clear(source: Any) {
        if (token !== source) return
        token = null
        channel = null
        publish(null)
    }

    private fun publish(channel: String?) {
        try {
            val service = owner.session.notifications()
            try {
                service.setVisibleChannels(listOfNotNull(channel))
            } finally {
                service.release()
                service.close()
            }
        } catch (_: Exception) {
            // Reconnect/closure does not grant another account's visibility. The next actual
            // connection or native visibility event reuses this original owner only.
        }
    }

    override fun onCleared() {
        retirement.close()
    }
}
