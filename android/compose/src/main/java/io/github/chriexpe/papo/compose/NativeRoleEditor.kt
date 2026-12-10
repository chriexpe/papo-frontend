package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import dev.chrisbanes.haze.hazeSource

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeRoleAdministrationEditor(
    existing: NativeAdministrationRoleDisplay?,
    people: List<NativeAdministrationPersonDisplay>?,
    ready: Boolean,
    ui: NativeAdministrationPageDisplay,
    id: String?,
    onDirty: (Boolean) -> Unit,
    onSaved: () -> Unit,
    onSave: (String, String, NativeRolePermissionsDisplay, () -> Unit) -> Unit,
    onDelete: (() -> Unit) -> Unit,
    open: (String, String) -> Unit,
) {
    // The pre-upgrade cache did not know every permission. Editing an existing
    // role needs the acknowledged administration snapshot, never that cached fallback.
    if (id != null && !ready) {
        AdministrationEmpty(ui(R.string.role_edit_requires_refresh))
        return
    }
    if (id != null && existing == null) {
        AdministrationEmpty(ui(R.string.this_role_no_longer_exists))
        return
    }
    if (id != null && existing?.permissions == null) {
        AdministrationEmpty(ui(R.string.role_edit_requires_refresh))
        return
    }
    var name by rememberSaveable(id) { mutableStateOf(existing?.name.orEmpty()) }
    var color by rememberSaveable(id) { mutableStateOf(existing?.color.orEmpty()) }
    val initial =
        existing?.permissions
            ?: NativeRolePermissionsDisplay(false, false, false, false, false, false, false, false)
    // Seed once per role. Refreshed metadata affects the dirty comparison, not the user's draft.
    var permissions by
        rememberSaveable(id, stateSaver = nativeRolePermissionsSaver) {
            mutableStateOf(initial)
        }
    var delete by remember { mutableStateOf(false) }
    val changed =
        name != existing?.name.orEmpty() ||
            color != existing?.color.orEmpty() ||
            permissions != initial
    SideEffect { onDirty(changed) }
    val colorValid = administrationTextAccepts(FfiAdministrationText.ROLE_COLOUR, color)
    val valid = administrationTextAccepts(FfiAdministrationText.ROLE_NAME, name) && colorValid
    val target = LocalSettingTarget.current
    val list = rememberLazyListState()
    LaunchedEffect(target) {
        if (target.startsWith("role-") && target != "role-name")
            list.scrollToItem(
                when (target) {
                    "role-color" -> 1
                    "role-delete" -> 5
                    else -> 2
                }
            )
    }
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-role-editor"),
        state = list,
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item {
            OutlinedTextField(
                name,
                { name = it },
                Modifier.fillMaxWidth().then(settingTarget("role-name")).testTag("admin-role-name"),
                label = { Text(ui(R.string.role_name)) },
                singleLine = true,
                enabled = !ui.busy && ui.canSubmit,
                isError =
                    name.isNotEmpty() &&
                        !administrationTextAccepts(FfiAdministrationText.ROLE_NAME, name),
            )
        }
        item {
            NativeRoleColorEditor(color, colorValid, !ui.busy && ui.canSubmit) { color = it }
        }
        item {
            NativeRolePermissionsEditor(permissions, !ui.busy && ui.canSubmit) { permissions = it }
        }
        item {
            Button(
                enabled = valid && !ui.busy && ui.canSubmit && (id == null || changed),
                onClick = {
                    onSave(name, color, permissions, onSaved)
                },
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("save-role"),
            ) {
                Text(if (id == null) ui(R.string.create_role) else ui(R.string.save_role))
            }
        }
        if (id != null) {
            item {
                SettingsCard {
                    SettingsLink(
                        ui(R.string.people_with_this_role),
                        people
                            ?.let {
                                administrationPeople(it.count { person -> id in person.roles })
                            }
                            .orEmpty(),
                        Icons.Outlined.PeopleOutline,
                        { open("RolePeople/$id", "role-members") },
                    )
                }
            }
            item {
                OutlinedButton(
                    enabled = !ui.busy && ui.canSubmit,
                    onClick = { delete = true },
                    modifier =
                        Modifier.fillMaxWidth()
                            .heightIn(min = 48.dp)
                            .then(settingTarget("role-delete")),
                ) {
                    Text(ui(R.string.delete_role), color = MaterialTheme.colorScheme.error)
                }
            }
        }
    }
    if (delete && id != null)
        AdministrationDelete(
            ui(R.string.delete_named, name),
            ui(R.string.delete_role_confirmation),
            ui.busy,
            { delete = false },
            error = ui.error.takeIf(String::isNotBlank),
            confirmEnabled = ui.canSubmit,
        ) {
            onDelete {
                delete = false
                onSaved()
            }
        }
}

private val nativeRolePermissionsSaver =
    listSaver<NativeRolePermissionsDisplay, Boolean>(
        save = {
            listOf(
                it.manageServer,
                it.manageChannels,
                it.manageRoles,
                it.banMembers,
                it.pinMessage,
                it.everyoneMessage,
                it.sendAttachment,
                it.manageWebhooks,
            )
        },
        // A seven-bit saved editor cannot represent manage_webhooks. Reseed it
        // from the current server role rather than silently restoring that bit as false.
        restore = {
            if (it.size < 8) null
            else
                NativeRolePermissionsDisplay(it[0], it[1], it[2], it[3], it[4], it[5], it[6], it[7])
        },
    )
