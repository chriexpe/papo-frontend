@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiChannelItem
import com.papo.sdk.generated.FfiChannelKind
import com.papo.sdk.generated.FfiChannelMute
import com.papo.sdk.generated.FfiChannelNotificationMode
import com.papo.sdk.generated.FfiUpdateChannelUserSettingRequest
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** A timed mute's lengths, as before; null mutes until unmuted. */
private val MUTE_LENGTHS_MS: List<Pair<Int, Long?>> =
    listOf(
        R.string.mute_15_minutes to 15L * 60_000,
        R.string.mute_1_hour to 60L * 60_000,
        R.string.mute_8_hours to 8L * 60 * 60_000,
        R.string.mute_24_hours to 24L * 60 * 60_000,
        R.string.mute_until_unmuted to null,
    )

/** The backend's spelling of a mode, for `updateChannelSettings` (desktop's `NotifyMode`). */
private fun FfiChannelNotificationMode.backend(): String =
    when (this) {
        FfiChannelNotificationMode.ALL -> "all"
        FfiChannelNotificationMode.MENTIONS -> "only_mentions"
        FfiChannelNotificationMode.OFF -> "off"
    }

/**
 * A channel's long-press sheet, in the established layout: its notification mode on the server
 * (desktop's server card writes it the same way) and a timed mute on this phone, both the SDK's.
 */
@Composable
internal fun ChannelActionsSheet(
    scope: AccountScope,
    channel: FfiChannelItem,
    onDismiss: () -> Unit,
) {
    val coroutines = rememberCoroutineScope()
    val context = LocalContext.current
    val current = scope.channels.rows.items.firstOrNull { it.id == channel.id } ?: channel
    var policies by remember(channel.id) { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    val mute = scope.channelMute(channel.id)
    val mode =
        when (current.notify) {
            FfiChannelNotificationMode.ALL -> ui(R.string.all_messages)
            FfiChannelNotificationMode.OFF -> ui(R.string.notification_policy_nothing)
            FfiChannelNotificationMode.MENTIONS -> ui(R.string.mentions_only)
            null -> ""
        }
    fun setMode(value: FfiChannelNotificationMode) {
        if (busy) return
        busy = true
        error = ""
        policies = false
        coroutines.launch {
            try {
                scope.session
                    .operations()
                    .updateChannelSettings(
                        channel.id,
                        FfiUpdateChannelUserSettingRequest(value.backend()),
                    )
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                error = ui(R.string.notification_policy_failed)
            } finally {
                busy = false
            }
        }
    }
    fun setMute(value: FfiChannelMute?) {
        coroutines.launch {
            val notifications = scope.session.notifications()
            try {
                notifications.setChannelMute(channel.id, value)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                // The chips keep showing what the SDK holds.
            } finally {
                notifications.release()
            }
        }
    }

    // The sheet closes at once, as before; the mark outlives it on the account's scope.
    fun markRead() {
        scope.work.launch {
            try {
                scope.session.markChannelRead(channel.id)
                DeliveryNotifications.clear(context, scope.account, channel.id)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                // The badge keeps showing what the SDK holds.
            }
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 16.dp)
                .padding(bottom = 16.dp)
                .testTag("channel-actions")
        ) {
            Text(
                if (channel.kind == FfiChannelKind.VOICE) channel.name.orEmpty()
                else "#${channel.name.orEmpty()}",
                Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                style = MaterialTheme.typography.titleMedium,
            )
            ListItem(
                headlineContent = { Text(ui(R.string.notifications)) },
                supportingContent = { Text(mode) },
                leadingContent = { Icon(Icons.Outlined.Notifications, null) },
                trailingContent = { Icon(Icons.Outlined.ChevronRight, null) },
                modifier =
                    Modifier.testTag("channel-policy-menu").clickable { policies = !policies },
            )
            if (policies)
                listOf(
                        FfiChannelNotificationMode.ALL to R.string.all_messages,
                        FfiChannelNotificationMode.MENTIONS to R.string.mentions_only,
                        FfiChannelNotificationMode.OFF to R.string.notification_policy_nothing,
                    )
                    .forEach { (value, label) ->
                        Row(
                            Modifier.fillMaxWidth().heightIn(min = 48.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(
                                selected = current.notify == value,
                                onClick = { setMode(value) },
                                enabled = !busy,
                            )
                            TextButton(
                                enabled = !busy,
                                onClick = { setMode(value) },
                                modifier = Modifier.weight(1f),
                            ) {
                                Text(ui(label))
                            }
                        }
                    }
            if (error.isNotBlank()) Text(error, color = MaterialTheme.colorScheme.error)
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            Text(
                ui(R.string.mute_channel),
                Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                style = MaterialTheme.typography.titleSmall,
                color = MaterialTheme.colorScheme.primary,
            )
            if (mute != null) {
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        when (mute) {
                            is FfiChannelMute.Until ->
                                java.text.DateFormat.getDateTimeInstance(
                                        java.text.DateFormat.SHORT,
                                        java.text.DateFormat.SHORT,
                                    )
                                    .format(java.util.Date(mute.expiresAtUs / 1000))
                            else -> ui(R.string.mute_until_unmuted)
                        },
                        Modifier.weight(1f).padding(start = 16.dp),
                    )
                    TextButton(
                        onClick = { setMute(null) },
                        modifier = Modifier.testTag("channel-unmute"),
                    ) {
                        Text(ui(R.string.unmute_channel))
                    }
                }
            } else {
                FlowRow(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    MUTE_LENGTHS_MS.forEach { (label, length) ->
                        AssistChip(
                            onClick = {
                                setMute(
                                    if (length == null) FfiChannelMute.Indefinite
                                    else FfiChannelMute.Until(nowMicros() + length * 1000)
                                )
                            },
                            label = { Text(ui(label)) },
                            modifier = Modifier.testTag("channel-mute-${length ?: "forever"}"),
                        )
                    }
                }
            }
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            TextButton(
                onClick = {
                    markRead()
                    onDismiss()
                },
                modifier =
                    Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("channel-mark-read"),
            ) {
                Icon(Icons.Outlined.DoneAll, null)
                Spacer(Modifier.width(12.dp))
                Text(ui(R.string.mark_channel_as_read), Modifier.weight(1f))
            }
        }
    }
}
