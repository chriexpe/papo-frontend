package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.generated.FfiNotifications

/** How often telling the SDK is tried when a reconnect replaced the session's epoch meanwhile. */
private const val VISIBLE_ATTEMPTS = 3

/**
 * While [channelId]'s conversation is on screen and the app is in front, the SDK hears that it is
 * visible, so its messages don't notify (desktop's `set_visible_channels`); the conversation's
 * shown notifications are taken down when it opens or comes back to the front, as before.
 */
@Composable
internal fun ReportVisibleConversation(scope: AccountScope, channelId: String) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(scope, channelId, lifecycle) {
        val notifications = scope.session.notifications()
        fun shown(visible: Boolean) {
            tell(notifications, if (visible) listOf(channelId) else emptyList())
            if (visible) DeliveryNotifications.clear(context, scope.account, channelId)
        }
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> shown(true)
                Lifecycle.Event.ON_PAUSE -> shown(false)
                else -> {}
            }
        }
        lifecycle.addObserver(observer)
        onDispose {
            lifecycle.removeObserver(observer)
            tell(notifications, emptyList())
            notifications.release()
        }
    }
}

/** A local setter fenced to the session's current epoch: a reconnect meanwhile asks again. */
private fun tell(notifications: FfiNotifications, channelIds: List<String>) {
    repeat(VISIBLE_ATTEMPTS) {
        if (runCatching { notifications.setVisibleChannels(channelIds) }.isSuccess) return
    }
}
