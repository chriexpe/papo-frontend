package io.github.chriexpe.papo.compose

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.core.app.NotificationCompat
import com.papo.sdk.generated.FfiNotificationSettings
import com.papo.sdk.generated.FfiNotifications
import io.github.chriexpe.papo.notifications.MessageNotifications

internal const val SDK_NOTIFICATION_TOKEN = "papo.sdk.notification.token"
internal const val SDK_NOTIFICATION_MARKER = "papo.sdk.notification"
internal const val SDK_NOTIFICATION_TAG = "papo-sdk-message:"

/** Platform availability only; all trigger, mute, preview, sound and claim policy is SDK-owned. */
internal fun sdkNotificationAvailable(context: Context): Boolean =
    context
        .getSharedPreferences(SDK_NATIVE_PREFERENCES, 0)
        .getBoolean("notifications-enabled", true) && MessageNotifications.available(context)

internal data class SdkNotificationWords(
    val tag: String,
    val token: String,
    val group: String,
    val title: String,
    val body: String,
    val sound: Boolean,
)

internal enum class SdkNotificationHandoff {
    POSTED,
    UNAVAILABLE,
    FAILED,
}

/**
 * Original Android notification channel and private lock-screen presentation, with typed inputs.
 */
internal fun postSdkNotification(
    context: Context,
    words: SdkNotificationWords,
): SdkNotificationHandoff {
    MessageNotifications.ensureChannel(
        context,
        ui(R.string.notification_channel_name),
        ui(R.string.notification_channel_description),
    )
    if (!sdkNotificationAvailable(context)) return SdkNotificationHandoff.UNAVAILABLE
    return try {
        val manager =
            context.getSystemService(NotificationManager::class.java)
                ?: return SdkNotificationHandoff.UNAVAILABLE
        val identity =
            Uri.Builder()
                .scheme("papo-notification")
                .authority(context.packageName)
                .appendPath(words.token)
                .build()
        val intent =
            Intent(context, MainActivity::class.java)
                .setData(identity)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                .putExtra(SDK_NOTIFICATION_MARKER, true)
                .putExtra(SDK_NOTIFICATION_TOKEN, words.token)
        val open =
            PendingIntent.getActivity(
                context,
                0,
                intent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        val dismissed =
            PendingIntent.getBroadcast(
                context,
                0,
                Intent(context, SdkNotificationDismissedReceiver::class.java)
                    .setData(identity)
                    .putExtra(SDK_NOTIFICATION_TOKEN, words.token),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        val body = words.body.ifBlank { ui(R.string.new_message) }
        val notification =
            NotificationCompat.Builder(context, MessageNotifications.CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_message_notification)
                .setContentTitle(words.title)
                .setContentText(body)
                .setStyle(NotificationCompat.BigTextStyle().bigText(body))
                .setCategory(Notification.CATEGORY_MESSAGE)
                .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
                .setAutoCancel(true)
                .setContentIntent(open)
                .setDeleteIntent(dismissed)
                .setGroup(words.group)
                .setSilent(!words.sound)
                .setExtras(Bundle().apply { putString(SDK_NOTIFICATION_TOKEN, words.token) })
                .build()
        manager.notify(words.tag, 0, notification)
        SdkNotificationHandoff.POSTED
    } catch (_: Exception) {
        SdkNotificationHandoff.FAILED
    }
}

/**
 * A swipe only releases that original native item's action, without opening a client or account.
 */
class SdkNotificationDismissedReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        intent.getStringExtra(SDK_NOTIFICATION_TOKEN)?.let { token ->
            SdkPostedNotifications.items.take(token)?.close()
        }
    }
}

internal sealed interface SdkNotificationIntent {
    data class Posted(val action: SdkNotificationAction) : SdkNotificationIntent

    data object Inbox : SdkNotificationIntent
}

/** Consumes the OS intent once. Cold/legacy/FCM hints do not manufacture session authority. */
internal fun consumeSdkNotificationIntent(intent: Intent?): SdkNotificationIntent? {
    if (intent == null) return null
    val marked =
        intent.hasExtra(SDK_NOTIFICATION_MARKER) ||
            intent.hasExtra(MessageNotifications.EXTRA_MESSAGE_ID) ||
            intent.hasExtra("google.message_id")
    if (!marked) return null
    val token = intent.getStringExtra(SDK_NOTIFICATION_TOKEN)
    listOf(
            SDK_NOTIFICATION_MARKER,
            SDK_NOTIFICATION_TOKEN,
            MessageNotifications.EXTRA_SERVER,
            MessageNotifications.EXTRA_OWNER,
            MessageNotifications.EXTRA_CHANNEL,
            MessageNotifications.EXTRA_MESSAGE_ID,
            MessageNotifications.EXTRA_NOTIFICATION_ID,
            "google.message_id",
            "server_url",
            "owner_user_id",
            "channel_id",
            "message_id",
            "notification_id",
        )
        .forEach(intent::removeExtra)
    if (intent.data?.scheme == "papo-notification") intent.data = null
    return token?.let { SdkPostedNotifications.items.take(it) }?.let(SdkNotificationIntent::Posted)
        ?: SdkNotificationIntent.Inbox
}

/** OS removal and permission changes end only native posted-item lifetimes. */
internal fun pruneSdkNotifications(context: Context, validate: Boolean = false) {
    val manager = context.getSystemService(NotificationManager::class.java) ?: return
    val active =
        manager.activeNotifications
            .mapNotNull { notification ->
                val tag =
                    notification.tag?.takeIf { it.startsWith(SDK_NOTIFICATION_TAG) }
                        ?: return@mapNotNull null
                tag to notification.notification.extras.getString(SDK_NOTIFICATION_TOKEN).orEmpty()
            }
            .toMap()
    SdkPostedNotifications.items.prune(active).forEach { it.close() }
    if (validate) {
        val removed = SdkPostedNotifications.items.removeWhere { !it.valid() }
        removed.forEach { (tag, action) ->
            manager.cancel(tag, 0)
            action.close()
        }
    }
}

/** Committed SDK mutes remove matching native items; no native expiry or replacement policy. */
internal fun clearSdkMutedNotifications(
    context: Context,
    source: FfiNotifications,
    settings: FfiNotificationSettings,
) {
    val channels = settings.mutes.map { it.channelId }.toSet()
    if (channels.isEmpty()) return
    val removed = SdkPostedNotifications.items.removeWhere { it.mutedBy(source, channels) }
    val manager = context.getSystemService(NotificationManager::class.java)
    removed.forEach { (tag, action) ->
        try {
            manager?.cancel(tag, 0)
        } finally {
            action.close()
        }
    }
}

internal fun clearSdkNotifications(context: Context) {
    val manager = context.getSystemService(NotificationManager::class.java)
    manager
        ?.activeNotifications
        ?.filter { it.tag?.startsWith(SDK_NOTIFICATION_TAG) == true }
        ?.forEach { manager.cancel(it.tag, it.id) }
    SdkPostedNotifications.items.prune(emptyMap()).forEach { it.close() }
}
