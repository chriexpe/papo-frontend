package io.github.chriexpe.papo.compose

import android.app.NotificationManager
import android.content.Intent
import androidx.test.platform.app.InstrumentationRegistry
import io.github.chriexpe.papo.notifications.MessageNotifications
import org.junit.Assert.*
import org.junit.Test

class NotificationTest {
    private fun await(check: () -> Boolean) {
        val until = android.os.SystemClock.elapsedRealtime() + 5000
        while (!check() && android.os.SystemClock.elapsedRealtime() < until) android.os.SystemClock
            .sleep(20)
        assertTrue(check())
    }

    @Test
    fun sdkRendererHonorsDevicePreferenceAndKeepsNativeMessageReplacementPrivate() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        AppLanguage.update(context)
        val manager = context.getSystemService(NotificationManager::class.java)
        val prefs = context.getSharedPreferences(SDK_NATIVE_PREFERENCES, 0)
        val previous = prefs.getBoolean("notifications-enabled", true)
        val permission = android.Manifest.permission.POST_NOTIFICATIONS
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, permission)
        val tag = SDK_NOTIFICATION_TAG + "renderer-fixture"
        val words = SdkNotificationWords(tag, "first", "fixture-group", "Title", "Body", false)
        try {
            prefs.edit().putBoolean("notifications-enabled", false).commit()
            assertEquals(SdkNotificationHandoff.UNAVAILABLE, postSdkNotification(context, words))
            assertFalse(manager.activeNotifications.any { it.tag == tag })
            prefs.edit().putBoolean("notifications-enabled", true).commit()
            assertEquals(SdkNotificationHandoff.POSTED, postSdkNotification(context, words))
            assertEquals(
                SdkNotificationHandoff.POSTED,
                postSdkNotification(context, words.copy(token = "current")),
            )
            await { manager.activeNotifications.count { it.tag == tag } == 1 }
            val notification = manager.activeNotifications.single { it.tag == tag }.notification
            assertEquals(android.app.Notification.VISIBILITY_PRIVATE, notification.visibility)
            assertEquals("current", notification.extras.getString(SDK_NOTIFICATION_TOKEN))
            assertEquals("fixture-group", notification.group)
        } finally {
            manager.cancel(tag, 0)
            prefs.edit().putBoolean("notifications-enabled", previous).commit()
        }
    }

    @Test
    fun coldSdkAndLegacyTapsOpenTheInboxWithoutManufacturingAnAccountTarget() {
        val local =
            Intent()
                .putExtra(SDK_NOTIFICATION_MARKER, true)
                .putExtra(SDK_NOTIFICATION_TOKEN, "no-live-native-owner")
        assertEquals(SdkNotificationIntent.Inbox, consumeSdkNotificationIntent(local))
        assertNull(consumeSdkNotificationIntent(local))
        val legacy =
            Intent()
                .putExtra(MessageNotifications.EXTRA_MESSAGE_ID, "old-message")
                .putExtra(MessageNotifications.EXTRA_OWNER, "old-owner")
        assertEquals(SdkNotificationIntent.Inbox, consumeSdkNotificationIntent(legacy))
        assertFalse(legacy.hasExtra(MessageNotifications.EXTRA_OWNER))
        assertNull(consumeSdkNotificationIntent(legacy))
        val pushed =
            Intent()
                .putExtra("google.message_id", "provider-hint")
                .putExtra("channel_id", "untrusted-channel")
        assertEquals(SdkNotificationIntent.Inbox, consumeSdkNotificationIntent(pushed))
        assertNull(consumeSdkNotificationIntent(pushed))
        assertNull(
            consumeSdkNotificationIntent(Intent().putExtra("channel_id", "untrusted-channel"))
        )
    }
}
