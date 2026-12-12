package io.github.chriexpe.papo.compose

import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage

/**
 * Firebase's way into the app, closed until push is activated on the SDK. The real FCM delivery
 * contract is unverified (the backend hands push to its separate papo-push relay, and no build here
 * has Firebase configured), so a token is not registered and a message is dropped; the live
 * connection and [BackgroundSyncWorker] deliver meanwhile.
 *
 * Activating it means: confirm on a real device that papo-push sends data-only messages (a
 * notification payload would be drawn by Android outside the SDK's single claim); register the
 * token for each signed-in account with `FfiNotifications.registerPush(FfiPushDevice(token,
 * "android", device name, "fcm", the Firebase project id))`, and reconcile it at start, on a token
 * or permission change and on account changes; before sign-out let the removal job clean the
 * registration up (its Pending/Unknown push states need a place to show); and on a message call
 * `FfiClient.pushWake(account, deadline, cancellation)` and show what it claimed through
 * `AppNotifications.showClaimed`.
 */
class PapoMessagingService : FirebaseMessagingService() {
    override fun onNewToken(token: String) {
        // Not registered while push is closed; see the class comment.
    }

    override fun onMessageReceived(message: RemoteMessage) {
        // Dropped while push is closed; the live connection and periodic sync deliver.
    }
}
