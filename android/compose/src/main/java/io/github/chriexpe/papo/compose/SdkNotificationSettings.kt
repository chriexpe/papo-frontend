@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import com.papo.sdk.accountPolicies
import com.papo.sdk.generated.*
import dev.chrisbanes.haze.hazeSource
import io.github.chriexpe.papo.notifications.MessageNotifications
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow

@Composable
internal fun SdkNotificationSettings(owner: SdkSessionOwner) {
    val context = LocalContext.current
    val prefs = LocalClientPreferences.current
    val alerts = LocalSdkMessageAlerts.current
    val account = rememberSdkAccountNotificationPolicy(owner)
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    var available by remember { mutableStateOf(MessageNotifications.available(context)) }
    val permission =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
            available = MessageNotifications.available(context)
            alerts?.refresh()
        }
    LaunchedEffect(lifecycle) {
        lifecycle.currentStateFlow.collect {
            if (it.isAtLeast(androidx.lifecycle.Lifecycle.State.RESUMED)) {
                available = MessageNotifications.available(context)
                alerts?.refresh()
            }
        }
    }
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("notification-settings"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 40.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item {
            SettingsCard {
                SettingsSwitch(
                    ui(R.string.message_notifications),
                    ui(R.string.notifications_description),
                    prefs.boolean("notifications-enabled"),
                    "notifications-enabled",
                ) {
                    prefs.set("notifications-enabled", it)
                    available = MessageNotifications.available(context)
                    alerts?.refresh()
                }
                SettingsDivider()
                SettingsSwitch(
                    ui(R.string.reply_notifications_default),
                    ui(R.string.reply_notifications_default_description),
                    prefs.replyNotifications,
                    "reply-notifications",
                ) {
                    prefs.set("reply-notifications", it)
                }
                Text(
                    ui(R.string.sdk_notification_reply_gap),
                    Modifier.padding(horizontal = 20.dp, vertical = 12.dp),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        item {
            SettingsCard {
                SettingsLink(
                    if (available) ui(R.string.android_notifications_allowed)
                    else ui(R.string.allow_android_notifications),
                    ui(R.string.manage_permission_sound_and_notification_channels),
                    Icons.Outlined.NotificationsActive,
                    {
                        if (
                            Build.VERSION.SDK_INT >= 33 &&
                                context.checkSelfPermission(
                                    android.Manifest.permission.POST_NOTIFICATIONS
                                ) != android.content.pm.PackageManager.PERMISSION_GRANTED
                        )
                            permission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
                        else
                            context.startActivity(
                                Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                                    .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
                            )
                    },
                    target = "notification-permission",
                )
                SettingsDivider()
                SettingsLink(
                    ui(R.string.android_notification_settings),
                    ui(R.string.choose_sound_vibration_and_lock_screen_visibility),
                    Icons.Outlined.Settings,
                    {
                        context.startActivity(
                            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                                .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
                        )
                    },
                )
            }
        }
        item {
            SettingsCard {
                Column(
                    Modifier.then(settingTarget("notification-delivery")).padding(20.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        ui(R.string.background_delivery),
                        style = MaterialTheme.typography.titleMedium,
                    )
                    Text(
                        when {
                            !prefs.boolean("notifications-enabled") ->
                                ui(R.string.notifications_are_off_on_this_device)
                            !available -> ui(R.string.allow_android_notifications_to_receive_alerts)
                            account == null -> ui(R.string.sdk_notification_settings_unknown)
                            account.enabled == false -> ui(R.string.server_notifications_disabled)
                            else -> ui(R.string.sdk_notification_push_gated)
                        },
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Text(
                        ui(R.string.notification_preferences_description),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

/** Current backend switches are read only here; the visible preference remains device-wide. */
@Composable
private fun rememberSdkAccountNotificationPolicy(owner: SdkSessionOwner): FfiAccountNotifications? {
    var account by remember(owner) { mutableStateOf<FfiAccountNotifications?>(null) }
    SdkSessionObservation(
        owner,
        remember(owner) {
            flow {
                val service = owner.session.notifications()
                try {
                    emitAll(service.accountPolicies())
                } finally {
                    service.release()
                    service.close()
                }
            }
        },
        onFailure = { account = null },
        apply = { account = (it as? FfiAccountNotificationEvent.Known)?.settings },
    )
    return account
}
