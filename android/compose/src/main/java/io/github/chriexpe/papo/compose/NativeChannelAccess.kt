package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.newChannelRoleAccess
import dev.chrisbanes.haze.hazeSource

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeChannelAccessAdministration(
    roles: List<NativeAdministrationRoleDisplay>,
    ui: NativeAdministrationPageDisplay,
    rules: List<NativeChannelRuleDisplay>?,
    loading: Boolean,
    error: String,
    onRefresh: () -> Unit,
    onRemove: (String, () -> Unit) -> Unit,
    onSave: (String, NativeChannelAccessDisplay, () -> Unit) -> Unit,
) {
    var editing by remember { mutableStateOf<NativeChannelRuleDisplay?>(null) }
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-channel-access"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Text(
                ui(R.string.channel_access_description),
                style = MaterialTheme.typography.bodyMedium,
            )
        }
        if (loading) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        if (error.isNotBlank()) item { SettingsError(error, onRefresh) }
        if (!loading && rules?.isEmpty() == true)
            item { AdministrationEmpty(ui(R.string.everyone_can_access_this_channel)) }
        items(rules.orEmpty(), key = { it.roleId }) { rule ->
            SettingsCard {
                SettingsLink(
                    rule.roleName,
                    listOfNotNull(
                            if (rule.access.read) uiLabel("Read") else null,
                            if (rule.access.send) uiLabel("Send") else null,
                            if (rule.access.deleteMessages) ui(R.string.moderate) else null,
                            if (rule.access.connectVoice) uiLabel("Voice") else null,
                        )
                        .joinToString(" · ")
                        .ifEmpty { ui(R.string.no_permissions) },
                    Icons.Outlined.Shield,
                    { editing = rule },
                )
            }
        }
        item {
            SettingsLabel(ui(R.string.add_a_role))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                roles
                    .filter { r -> rules?.none { it.roleId == r.id } == true }
                    .forEach { role ->
                        AssistChip(
                            onClick = {
                                editing =
                                    NativeChannelRuleDisplay(
                                        role.id,
                                        role.name,
                                        newChannelRoleAccess().let {
                                            NativeChannelAccessDisplay(
                                                it.read,
                                                it.send,
                                                it.delete,
                                                it.voice,
                                            )
                                        },
                                    )
                            },
                            label = { Text(role.name) },
                            leadingIcon = { Icon(Icons.Outlined.Add, null) },
                            enabled = !ui.busy && ui.canSubmit && !loading,
                        )
                    }
            }
        }
    }
    editing?.let { rule ->
        var read by remember(rule.roleId) { mutableStateOf(rule.access.read) }
        var send by remember(rule.roleId) { mutableStateOf(rule.access.send) }
        var moderate by remember(rule.roleId) { mutableStateOf(rule.access.deleteMessages) }
        var voice by remember(rule.roleId) { mutableStateOf(rule.access.connectVoice) }
        AlertDialog(
            onDismissRequest = { if (!ui.busy) editing = null },
            title = { Text(rule.roleName) },
            text = {
                Column {
                    AdministrationToggle(
                        ui(R.string.read_channel),
                        read,
                        !ui.busy && ui.canSubmit,
                    ) {
                        read = it
                    }
                    AdministrationToggle(
                        ui(R.string.send_messages),
                        send,
                        !ui.busy && ui.canSubmit,
                    ) {
                        send = it
                    }
                    AdministrationToggle(
                        ui(R.string.delete_messages),
                        moderate,
                        !ui.busy && ui.canSubmit,
                    ) {
                        moderate = it
                    }
                    AdministrationToggle(
                        ui(R.string.connect_to_voice),
                        voice,
                        !ui.busy && ui.canSubmit,
                    ) {
                        voice = it
                    }
                    if (rules?.any { it.roleId == rule.roleId } == true)
                        TextButton(
                            enabled = !ui.busy && ui.canSubmit,
                            onClick = {
                                onRemove(rule.roleId) { editing = null }
                            },
                        ) {
                            Text(
                                ui(R.string.remove_role_rule),
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                    if (ui.error.isNotBlank())
                        Text(ui.error, color = MaterialTheme.colorScheme.error)
                }
            },
            confirmButton = {
                TextButton(
                    enabled = !ui.busy && ui.canSubmit,
                    onClick = {
                        onSave(
                            rule.roleId,
                            NativeChannelAccessDisplay(read, send, moderate, voice),
                        ) {
                            editing = null
                        }
                    },
                ) {
                    Text(ui(R.string.save))
                }
            },
            dismissButton = {
                TextButton(enabled = !ui.busy, onClick = { editing = null }) {
                    Text(ui(R.string.cancel))
                }
            },
        )
    }
}
