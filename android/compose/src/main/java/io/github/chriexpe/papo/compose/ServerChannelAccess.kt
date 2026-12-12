@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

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
import com.papo.sdk.generated.FfiChannelPermissionEntry
import com.papo.sdk.generated.FfiChannelPermissions
import com.papo.sdk.generated.FfiOperationValue
import com.papo.sdk.generated.FfiUpdateChannelPermissionsRequest
import com.papo.sdk.generated.newChannelRoleAccess
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.CancellationException

/**
 * Who may read, send, moderate and connect in one channel, by role (the backend's per-role
 * overrides, read with `channelPermissions` and changed one role at a time).
 */
@Composable
internal fun ServerChannelAccess(scope: AccountScope, calls: AdminCalls, id: String) {
    var rules by remember(id) { mutableStateOf<List<FfiChannelPermissionEntry>?>(null) }
    var reload by remember(id) { mutableIntStateOf(0) }
    var editing by remember(id) { mutableStateOf<String?>(null) }
    LaunchedEffect(id, reload) {
        rules =
            try {
                val result = scope.session.operations().channelPermissions(id)
                (result.value as? FfiOperationValue.ChannelPermissions)
                    ?.value
                    ?.permissions
                    .orEmpty()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                calls.error = ui(R.string.couldn_t_load_channel_access)
                emptyList()
            }
    }
    val roles = scope.roles
    val known = rules
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-channel-access"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Text(
                ui(R.string.channel_access_description),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (known == null) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        else if (known.isEmpty())
            item { AdministrationEmpty(ui(R.string.everyone_can_access_this_channel)) }
        known.orEmpty().forEach { rule ->
            val roleId = rule.roleId ?: return@forEach
            item(key = roleId) {
                ChannelRoleRule(
                    rule.roleName ?: roles.firstOrNull { it.id == roleId }?.name.orEmpty(),
                    rule.permissions,
                    expanded = editing == roleId,
                    busy = calls.busy,
                    onExpand = { editing = if (editing == roleId) null else roleId },
                    onSave = { permissions ->
                        calls.run(
                            ui(R.string.channel_access_saved),
                            done = {
                                editing = null
                                reload++
                            },
                        ) {
                            scope.session
                                .operations()
                                .updateChannelPermissions(
                                    id,
                                    roleId,
                                    FfiUpdateChannelPermissionsRequest(permissions),
                                )
                        }
                    },
                    onRemove = {
                        calls.run(
                            ui(R.string.role_rule_removed),
                            done = {
                                editing = null
                                reload++
                            },
                        ) {
                            scope.session.operations().removeChannelRole(id, roleId)
                        }
                    },
                )
            }
        }
        val unused = roles.filter { role -> known.orEmpty().none { it.roleId == role.id } }
        if (known != null && unused.isNotEmpty()) {
            item { SettingsLabel(ui(R.string.add_a_role)) }
            items(unused, key = { "add/${it.id}" }) { role ->
                ChannelRoleRule(
                    role.name.orEmpty(),
                    null,
                    expanded = editing == role.id,
                    busy = calls.busy,
                    onExpand = { editing = if (editing == role.id) null else role.id },
                    onSave = { permissions ->
                        calls.run(
                            ui(R.string.channel_access_saved),
                            done = {
                                editing = null
                                reload++
                            },
                        ) {
                            scope.session
                                .operations()
                                .updateChannelPermissions(
                                    id,
                                    role.id,
                                    FfiUpdateChannelPermissionsRequest(permissions),
                                )
                        }
                    },
                    onRemove = null,
                )
            }
        }
    }
}

/** One role's rule in a channel: its summary, and when expanded its four switches. */
@Composable
private fun ChannelRoleRule(
    name: String,
    permissions: FfiChannelPermissions?,
    expanded: Boolean,
    busy: Boolean,
    onExpand: () -> Unit,
    onSave: (FfiChannelPermissions) -> Unit,
    onRemove: (() -> Unit)?,
) {
    // A role being added starts from the SDK's defaults, as desktop's Add role does.
    val initial = remember { newChannelRoleAccess() }
    var read by remember(permissions) { mutableStateOf(permissions?.readChannel ?: initial.read) }
    var send by remember(permissions) { mutableStateOf(permissions?.sendMessages ?: initial.send) }
    var moderate by
        remember(permissions) { mutableStateOf(permissions?.deleteMessages ?: initial.delete) }
    var voice by
        remember(permissions) { mutableStateOf(permissions?.connectVoice ?: initial.voice) }
    SettingsCard {
        SettingsLink(
            name,
            if (permissions == null) ui(R.string.add_a_role)
            else
                listOfNotNull(
                        if (permissions.readChannel == true) ui(R.string.read_channel) else null,
                        if (permissions.sendMessages == true) ui(R.string.send_messages) else null,
                        if (permissions.deleteMessages == true) ui(R.string.moderate) else null,
                        if (permissions.connectVoice == true) ui(R.string.connect_to_voice)
                        else null,
                    )
                    .joinToString(" · ")
                    .ifEmpty { ui(R.string.no_permissions) },
            Icons.Outlined.Badge,
            onExpand,
        )
        if (expanded)
            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                AdministrationToggle(ui(R.string.read_channel), read, !busy) { read = it }
                AdministrationToggle(ui(R.string.send_messages), send, !busy) { send = it }
                AdministrationToggle(ui(R.string.delete_messages), moderate, !busy) {
                    moderate = it
                }
                AdministrationToggle(ui(R.string.connect_to_voice), voice, !busy) { voice = it }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        enabled = !busy,
                        onClick = { onSave(FfiChannelPermissions(read, send, moderate, voice)) },
                    ) {
                        Text(ui(R.string.save))
                    }
                    if (onRemove != null)
                        TextButton(enabled = !busy, onClick = onRemove) {
                            Text(
                                ui(R.string.remove_role_rule),
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                }
            }
    }
}
