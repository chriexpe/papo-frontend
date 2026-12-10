package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.hazeSource

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeWebhookAdministrationList(
    channels: List<NativeAdministrationChannelDisplay>,
    hooks: NativeWebhookManagementDisplay,
    onRefresh: () -> Unit,
    onRevoke: (String, () -> Unit) -> Unit,
    avatar: @Composable (NativeWebhookDisplay, Modifier) -> Unit,
    open: (String, String) -> Unit,
) {
    var revoking by remember { mutableStateOf<NativeWebhookDisplay?>(null) }
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-webhooks"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Button(
                enabled =
                    !hooks.busy &&
                        !hooks.creationUnconfirmed &&
                        hooks.canSubmit &&
                        !hooks.loading &&
                        hooks.loaded,
                modifier = Modifier.testTag("create-webhook"),
                onClick = { open("New webhook", "") },
            ) {
                Icon(Icons.Outlined.Add, null)
                Spacer(Modifier.width(8.dp))
                Text(ui(R.string.create_webhook))
            }
        }
        if (hooks.error.isNotBlank())
            item {
                SettingsError(
                    hooks.error,
                    if (!hooks.busy && !hooks.loading) onRefresh else null,
                )
            }
        if (hooks.loading) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        if (hooks.loaded && hooks.hooks.isEmpty())
            item { AdministrationEmpty(ui(R.string.no_webhooks)) }
        items(hooks.hooks, key = { it.id }) { hook ->
            SettingsCard {
                ListItem(
                    headlineContent = {
                        Text(hook.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    },
                    supportingContent = {
                        Column {
                            if (hook.displayName.isNotBlank())
                                Text(ui(R.string.webhook_displays_as, hook.displayName))
                            Text(
                                channels.firstOrNull { it.id == hook.channelId }?.name
                                    ?: hook.channelId
                            )
                        }
                    },
                    leadingContent = {
                        avatar(hook, Modifier)
                    },
                    trailingContent = { Icon(Icons.Outlined.ChevronRight, null) },
                    colors =
                        ListItemDefaults.colors(
                            containerColor = androidx.compose.ui.graphics.Color.Transparent
                        ),
                    modifier =
                        Modifier.testTag("webhook-${hook.id}").clickable(
                            enabled = !hooks.busy && !hooks.creationUnconfirmed && hooks.canSubmit
                        ) {
                            open("Webhook/${hook.id}", "")
                        },
                )
                TextButton(
                    enabled = !hooks.busy && !hooks.creationUnconfirmed && hooks.canSubmit,
                    modifier = Modifier.testTag("revoke-${hook.id}"),
                    onClick = { revoking = hook },
                ) {
                    Icon(Icons.Outlined.LinkOff, null)
                    Spacer(Modifier.width(8.dp))
                    Text(ui(R.string.revoke_webhook), color = MaterialTheme.colorScheme.error)
                }
            }
        }
    }
    revoking?.let { hook ->
        AlertDialog(
            onDismissRequest = { if (!hooks.busy) revoking = null },
            title = { Text(ui(R.string.revoke_webhook_title, hook.name)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(ui(R.string.revoke_webhook_explanation))
                    if (hooks.error.isNotBlank()) SettingsError(hooks.error)
                }
            },
            confirmButton = {
                TextButton(
                    enabled = !hooks.busy && !hooks.creationUnconfirmed && hooks.canSubmit,
                    modifier = Modifier.testTag("confirm-revoke-webhook"),
                    onClick = { onRevoke(hook.id) { revoking = null } },
                ) {
                    Text(ui(R.string.revoke_webhook))
                }
            },
            dismissButton = {
                TextButton(enabled = !hooks.busy, onClick = { revoking = null }) {
                    Text(ui(R.string.cancel))
                }
            },
        )
    }
}
