@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.ChannelState
import com.papo.sdk.channelDeliveries
import com.papo.sdk.generated.*

/** Original channel popup; the service owns policy admission, commits and timed mute retirement. */
@Composable
internal fun SdkChannelActionsSheet(
    owner: SdkSessionOwner,
    channel: FfiChannelItem,
    onDismiss: () -> Unit,
) {
    val state =
        viewModel(owner, "sdk-channel-policy-${channel.id}") {
            SdkNotificationPolicyState(owner)
        }
    val channels = remember(owner) { ChannelState() }
    SdkSessionObservation(
        owner,
        remember(owner) { owner.session.channelDeliveries() },
        onFailure = { channels.close() },
        apply = channels::apply,
    )
    DisposableEffect(channels) { onDispose { channels.close() } }
    LaunchedEffect(owner, channel.id) { state.refresh() }
    val current = channels.rows.items.firstOrNull { it.id == channel.id }
    val settings = rememberSdkNotificationSettings(owner)
    SdkChannelActionsForm(
        current ?: channel,
        current?.notificationSettings,
        settings?.mutes?.firstOrNull { it.channelId == channel.id }?.mute,
        settings != null,
        state.busy,
        current != null && !state.uncertain,
        state.error,
        state.notice,
        onPolicy = { state.apply(channel.id, it) },
        onMute = { state.muteDuration(channel.id, it) },
        onUnmute = { state.mute(channel.id, null) },
        onMarkRead = state::markChannelUnavailable,
        onDismiss = onDismiss,
    )
}

@Composable
internal fun SdkChannelActionsForm(
    channel: FfiChannelItem,
    policy: String?,
    mute: FfiChannelMute?,
    muteKnown: Boolean,
    busy: Boolean,
    canChangePolicy: Boolean,
    error: String,
    notice: String,
    onPolicy: (String) -> Unit,
    onMute: (Long) -> Unit,
    onUnmute: () -> Unit,
    onMarkRead: () -> Unit,
    onDismiss: () -> Unit,
) {
    var policies by remember(channel.id) { mutableStateOf(false) }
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
                supportingContent = { Text(sdkNotificationPolicyLabel(policy)) },
                leadingContent = { Icon(Icons.Outlined.Notifications, null) },
                trailingContent = { Icon(Icons.Outlined.ChevronRight, null) },
                modifier =
                    Modifier.testTag("channel-policy-menu").clickable { policies = !policies },
            )
            if (policies)
                listOf(
                        "all" to R.string.all_messages,
                        "only_mentions" to R.string.mentions_only,
                        "off" to R.string.notification_policy_nothing,
                    )
                    .forEach { (value, label) ->
                        Row(
                            Modifier.fillMaxWidth().heightIn(min = 48.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(
                                selected = policy == value,
                                onClick = {
                                    onPolicy(value)
                                    policies = false
                                },
                                enabled = !busy && canChangePolicy,
                            )
                            TextButton(
                                enabled = !busy && canChangePolicy,
                                onClick = {
                                    onPolicy(value)
                                    policies = false
                                },
                                modifier = Modifier.weight(1f),
                            ) {
                                Text(ui(label))
                            }
                        }
                    }
            if (error.isNotBlank()) Text(error, color = MaterialTheme.colorScheme.error)
            if (notice.isNotBlank()) Text(notice, style = MaterialTheme.typography.bodySmall)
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
                            FfiChannelMute.Indefinite -> ui(R.string.mute_until_unmuted)
                            is FfiChannelMute.Until ->
                                java.text.DateFormat.getDateTimeInstance(
                                        java.text.DateFormat.SHORT,
                                        java.text.DateFormat.SHORT,
                                    )
                                    .format(java.util.Date(mute.expiresAtUs / 1_000L))
                            FfiChannelMute.Unsupported ->
                                ui(R.string.sdk_notification_settings_unknown)
                        },
                        Modifier.weight(1f).padding(start = 16.dp),
                    )
                    TextButton(
                        enabled = !busy && muteKnown,
                        onClick = onUnmute,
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
                    listOf(
                            R.string.mute_15_minutes to 15L * 60_000,
                            R.string.mute_1_hour to 60L * 60_000,
                            R.string.mute_8_hours to 8L * 60 * 60_000,
                            R.string.mute_24_hours to 24L * 60 * 60_000,
                            R.string.mute_until_unmuted to Long.MAX_VALUE,
                        )
                        .forEach { (label, duration) ->
                            AssistChip(
                                enabled = !busy && muteKnown,
                                onClick = { onMute(duration) },
                                label = { Text(ui(label)) },
                                modifier = Modifier.testTag("channel-mute-$duration"),
                            )
                        }
                }
            }
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            TextButton(
                enabled = !busy,
                onClick = onMarkRead,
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

internal fun sdkNotificationPolicyLabel(value: String?): String =
    when (value) {
        "all" -> ui(R.string.all_messages)
        "off" -> ui(R.string.notification_policy_nothing)
        "only_mentions" -> ui(R.string.mentions_only)
        else -> ui(R.string.sdk_notification_settings_unknown)
    }
