package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeWebhookCreation(
    channels: List<NativeAdministrationChannelDisplay>,
    hooks: NativeWebhookManagementDisplay,
    dirty: (Boolean) -> Unit,
    saved: () -> Unit,
    onCreate: (String, String, () -> Unit) -> Unit,
) {
    var name by rememberSaveable { mutableStateOf("") }
    var selected by rememberSaveable { mutableStateOf("") }
    var expanded by remember { mutableStateOf(false) }
    LaunchedEffect(name, selected) { dirty(name.isNotEmpty() || selected.isNotEmpty()) }
    Column(
        Modifier.fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(20.dp)
            .testTag("new-webhook"),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        if (hooks.error.isNotBlank()) SettingsError(hooks.error)
        OutlinedTextField(
            name,
            { name = it },
            Modifier.fillMaxWidth().testTag("webhook-name"),
            singleLine = true,
            enabled = !hooks.busy && !hooks.creationUnconfirmed && hooks.canSubmit,
            label = { Text(ui(R.string.webhook_name)) },
            isError =
                name.isNotEmpty() &&
                    !administrationTextAccepts(FfiAdministrationText.WEBHOOK_NAME, name),
            supportingText = { Text(ui(R.string.webhook_name_limit)) },
        )
        Box {
            OutlinedButton(
                enabled = !hooks.busy && !hooks.creationUnconfirmed && hooks.canSubmit,
                onClick = { expanded = true },
                modifier = Modifier.testTag("webhook-channel"),
            ) {
                Text(
                    channels.firstOrNull { it.id == selected }?.name ?: ui(R.string.choose_channel)
                )
                Icon(Icons.Outlined.ExpandMore, null)
            }
            DropdownMenu(expanded, { expanded = false }) {
                channels.forEach { channel ->
                    DropdownMenuItem(
                        text = { Text(channel.name) },
                        onClick = {
                            selected = channel.id
                            expanded = false
                        },
                        leadingIcon = {
                            Icon(
                                if (channel.kind == "voice") Icons.Outlined.VolumeUp
                                else Icons.Outlined.Tag,
                                null,
                            )
                        },
                    )
                }
            }
        }
        if (channels.isEmpty()) Text(ui(R.string.webhook_no_channels))
        Button(
            enabled =
                !hooks.busy &&
                    !hooks.creationUnconfirmed &&
                    hooks.canSubmit &&
                    administrationTextAccepts(FfiAdministrationText.WEBHOOK_NAME, name) &&
                    channels.any { it.id == selected },
            onClick = { onCreate(selected, name, saved) },
            modifier = Modifier.testTag("save-new-webhook"),
        ) {
            Text(ui(R.string.create_webhook))
        }
        if (hooks.creationUnconfirmed) Text(ui(R.string.sdk_admin_webhook_unknown))
    }
}
