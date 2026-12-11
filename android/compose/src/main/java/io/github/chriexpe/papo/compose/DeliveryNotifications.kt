package io.github.chriexpe.papo.compose

import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.core.app.NotificationCompat
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiNotificationPlace
import com.papo.sdk.generated.FfiNotificationText
import io.github.chriexpe.papo.notifications.MessageNotifications

/** What a shown notification opens: the account, its conversation and the message in it. */
internal data class NotifiedMessage(
    val account: FfiAccountId,
    val channelId: String,
    val messageId: String,
) {
    companion object {
        private const val SERVER = "papo.notified.server"
        private const val USER = "papo.notified.user"
        private const val CHANNEL = "papo.notified.channel"
        private const val MESSAGE = "papo.notified.message"

        /** The message a notification's intent names, if it is one. */
        fun of(intent: Intent?): NotifiedMessage? {
            val extras = intent?.extras ?: return null
            val server = extras.getString(SERVER) ?: return null
            val user = extras.getString(USER) ?: return null
            val channel = extras.getString(CHANNEL) ?: return null
            val message = extras.getString(MESSAGE) ?: return null
            return NotifiedMessage(FfiAccountId(server, user), channel, message)
        }
    }

    /** The intent a tap sends, standing on its own after the process is gone. */
    fun intent(context: Context): Intent =
        Intent(context, MainActivity::class.java)
            // A distinct address per message, so two notifications keep two intents.
            .setData(
                Uri.Builder()
                    .scheme("papo-notified")
                    .authority(context.packageName)
                    .appendPath(account.serverId)
                    .appendPath(account.userId)
                    .appendPath(channelId)
                    .appendPath(messageId)
                    .build()
            )
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            .putExtra(SERVER, account.serverId)
            .putExtra(USER, account.userId)
            .putExtra(CHANNEL, channelId)
            .putExtra(MESSAGE, messageId)
}

/** A notification's title and body (desktop's words, `notifier/text.rs`). */
internal data class NotificationWords(val title: String, val body: String) {
    companion object {
        /**
         * The words of the SDK's facts: "{author} · #{channel}", or "{author}" for a direct
         * message, with " ({server})" while [severalServers]; the body is the message's one line,
         * or "New message" ("Direct message") when it is not shown. [nameOf] names a mentioned
         * person.
         */
        fun of(
            text: FfiNotificationText,
            severalServers: Boolean,
            nameOf: (String) -> String?,
        ): NotificationWords {
            val author = text.sender ?: ui(R.string.someone)
            val place = text.place
            val title =
                when {
                    place is FfiNotificationPlace.Channel && place.name != null ->
                        ui(R.string.notification_title_channel, author, place.name!!)
                    else -> author
                }
            val server = text.server
            val titled =
                if (server != null && severalServers)
                    ui(R.string.notification_title_server, title, server)
                else title
            val line = text.body?.let { snippetLine(it, nameOf) }?.takeIf { it.isNotBlank() }
            val body =
                line
                    ?: if (place is FfiNotificationPlace.Direct)
                        ui(R.string.notification_direct_message)
                    else ui(R.string.notification_new_message)
            return NotificationWords(titled, body)
        }
    }
}

/**
 * Shows the SDK's deliveries in the established look (the "messages" channel, private on the lock
 * screen, one group per conversation) and takes them down when their conversation opens. Which
 * messages notify, and with what, is the SDK's policy; this only presents.
 */
internal object DeliveryNotifications {
    private fun tag(message: NotifiedMessage) =
        "papo-notified:${message.account.serverId}:${message.account.userId}:${message.messageId}"

    private fun group(account: FfiAccountId, channelId: String) =
        "papo-notified:${account.serverId}:${account.userId}:$channelId"

    /** The channel, named in the app's language; the person's own sound and importance stay. */
    fun ensureChannel(context: Context) {
        MessageNotifications.ensureChannel(
            context,
            ui(R.string.notification_channel_name),
            ui(R.string.notification_channel_description),
        )
    }

    /** Whether Android lets the app show them (permission, app switch, channel not off). */
    fun available(context: Context): Boolean = MessageNotifications.available(context)

    fun post(context: Context, message: NotifiedMessage, words: NotificationWords, sound: Boolean) {
        ensureChannel(context)
        if (!available(context)) return
        val open =
            PendingIntent.getActivity(
                context,
                tag(message).hashCode() and 0x7fffffff,
                message.intent(context),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        val notification =
            NotificationCompat.Builder(context, MessageNotifications.CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_message_notification)
                .setContentTitle(words.title)
                .setContentText(words.body)
                .setStyle(NotificationCompat.BigTextStyle().bigText(words.body))
                .setCategory(NotificationCompat.CATEGORY_MESSAGE)
                .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
                .setAutoCancel(true)
                .setSilent(!sound)
                .setContentIntent(open)
                .setGroup(group(message.account, message.channelId))
                .build()
        context
            .getSystemService(NotificationManager::class.java)
            ?.notify(tag(message), 0, notification)
    }

    /** Takes down the shown notifications of [account]'s conversation [channelId]. */
    fun clear(context: Context, account: FfiAccountId, channelId: String) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        val wanted = group(account, channelId)
        manager.activeNotifications
            .filter { it.notification.group == wanted }
            .forEach { manager.cancel(it.tag, it.id) }
    }
}
