package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.FfiChannelItem
import com.papo.sdk.generated.FfiChannelKind

@Composable
internal fun rememberSdkNotificationPolicy(owner: SdkSessionOwner): SdkNotificationPolicyState =
    viewModel(owner, "sdk-channel-notification-preferences") { SdkNotificationPolicyState(owner) }

/** Original server card controls, driven by the applied SDK channel list. */
internal fun LazyListScope.sdkChannelNotificationPreferences(
    source: List<FfiChannelItem>,
    state: SdkNotificationPolicyState,
) {
    val channels = source.filter {
        it.kind == FfiChannelKind.TEXT || it.kind == FfiChannelKind.VOICE
    }
    if (channels.isEmpty()) return
    item {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(ui(R.string.channel_notifications), style = MaterialTheme.typography.titleSmall)
            Text(
                ui(R.string.notification_policy_description),
                style = MaterialTheme.typography.bodySmall,
            )
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                NotificationPolicyMenu(state.selected, !state.busy, Modifier.weight(1f)) {
                    state.selected = it
                }
                FilledTonalButton(
                    enabled = !state.busy,
                    onClick = state::applyAllUnavailable,
                    modifier = Modifier.testTag("apply-notifications-all"),
                ) {
                    if (state.busy) {
                        CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                        Spacer(Modifier.width(8.dp))
                        Text(ui(R.string.notification_policy_applying))
                    } else Text(ui(R.string.notification_policy_apply_all))
                }
            }
            if (state.notice.isNotBlank())
                Text(state.notice, style = MaterialTheme.typography.bodySmall)
            if (state.error.isNotBlank()) Text(state.error, color = MaterialTheme.colorScheme.error)
        }
    }
    items(channels, key = { it.id }) { channel ->
        var expanded by remember { mutableStateOf(false) }
        ListItem(
            headlineContent = {
                Text(channel.name.orEmpty(), maxLines = 2, overflow = TextOverflow.Ellipsis)
            },
            leadingContent = {
                Icon(
                    if (channel.kind == FfiChannelKind.VOICE) Icons.Outlined.VolumeUp
                    else Icons.Outlined.Tag,
                    null,
                )
            },
            trailingContent = {
                Box {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            sdkNotificationPolicyLabel(channel.notificationSettings),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Icon(Icons.Outlined.ChevronRight, null, Modifier.size(20.dp))
                    }
                    PolicyChoices(
                        expanded,
                        { expanded = false },
                        channel.notificationSettings.orEmpty(),
                    ) {
                        expanded = false
                        state.apply(channel.id, it)
                    }
                }
            },
            colors =
                ListItemDefaults.colors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainerLow
                ),
            modifier =
                Modifier.testTag("channel-notifications-${channel.id}").clickable(
                    enabled = !state.busy && !state.uncertain
                ) {
                    expanded = true
                },
        )
    }
}
