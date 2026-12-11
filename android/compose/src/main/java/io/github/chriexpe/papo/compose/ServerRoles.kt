@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiCreateRoleRequest
import com.papo.sdk.generated.FfiOperationValue
import com.papo.sdk.generated.FfiRoleDefinition
import com.papo.sdk.generated.FfiRolePermissions
import com.papo.sdk.generated.FfiRoleReplacement
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.CancellationException

/** A role name's longest length, in characters (the backend's). */
private const val ROLE_NAME_MOST = 32

/** The colour swatches, as before. */
private val ROLE_SWATCHES =
    listOf("#FF6338", "#F6BB00", "#2CB34A", "#32BDF1", "#168BFF", "#8454FF", "#F24691", "#99999F")

private val HEX_COLOR = Regex("#[0-9a-fA-F]{6}")

private fun roleColor(value: String?) = runCatching {
    Color(android.graphics.Color.parseColor(value))
}
    .getOrDefault(Color.Gray)

/** Every permission off. */
private val NO_PERMISSIONS =
    FfiRolePermissions(false, false, false, false, false, false, false, false)

/** A role's permissions with every bit known: one the server left out is off. */
private fun FfiRolePermissions?.complete() =
    FfiRolePermissions(
        this?.manageServer == true,
        this?.manageChannels == true,
        this?.manageRoles == true,
        this?.manageWebhooks == true,
        this?.banMembers == true,
        this?.pinMessage == true,
        this?.everyoneMessage == true,
        this?.sendAttachment == true,
    )

private val permissionsSaver =
    listSaver<FfiRolePermissions, Boolean>(
        save = {
            listOf(
                it.manageServer == true,
                it.manageChannels == true,
                it.manageRoles == true,
                it.manageWebhooks == true,
                it.banMembers == true,
                it.pinMessage == true,
                it.everyoneMessage == true,
                it.sendAttachment == true,
            )
        },
        restore = { FfiRolePermissions(it[0], it[1], it[2], it[3], it[4], it[5], it[6], it[7]) },
    )

/**
 * The roles' full definitions (permissions and colour), which the role list in the SDK's
 * observations doesn't carry; read with `roles()` when a Roles page opens and after each change.
 */
@Stable
internal class RoleDefinitions(private val scope: AccountScope) {
    var roles by mutableStateOf<List<FfiRoleDefinition>?>(null)
        private set

    var failed by mutableStateOf(false)
        private set

    suspend fun reload() {
        failed = false
        roles =
            try {
                (scope.session.operations().roles().value as? FfiOperationValue.Roles)
                    ?.value
                    ?.roles
                    .orEmpty()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                failed = true
                roles
            }
    }
}

/** How many listed people hold [roleId]. */
private fun AccountScope.holders(roleId: String) =
    members.everyone.count { listed -> listed.member.roles.any { it.id == roleId } }

@Composable
internal fun ServerRoleList(scope: AccountScope, calls: AdminCalls, open: (String) -> Unit) {
    val roles = scope.roles
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-roles"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Button(enabled = !calls.busy, onClick = { open(NEW_ROLE) }) {
                Icon(Icons.Outlined.Add, null)
                Text(ui(R.string.create_role))
            }
        }
        if (roles.isEmpty())
            item {
                AdministrationEmpty(
                    ui(R.string.no_roles_yet_roles_control_permissions_and_nickname_colors)
                )
            }
        items(roles, key = { it.id }) { role ->
            SettingsCard {
                SettingsLink(
                    role.name.orEmpty(),
                    administrationPeople(scope.holders(role.id)),
                    Icons.Outlined.Badge,
                    { open(role.id) },
                    leading = {
                        Box(Modifier.size(20.dp).background(roleColor(role.color), CircleShape))
                    },
                )
            }
        }
    }
}

/** The editor's route for a new role. */
internal const val NEW_ROLE = "new-role"

/**
 * One role's name, colour and eight permissions (`createRole`, or `updateRole`'s complete
 * replacement), who has it, and Delete.
 */
@Composable
internal fun ServerRoleEditor(
    scope: AccountScope,
    calls: AdminCalls,
    definitions: RoleDefinitions,
    id: String,
    onDirty: (Boolean) -> Unit,
    onSaved: () -> Unit,
    openPeople: (String) -> Unit,
) {
    val creating = id == NEW_ROLE
    LaunchedEffect(definitions) { if (definitions.roles == null) definitions.reload() }
    val known = definitions.roles
    if (!creating && known == null) {
        if (definitions.failed) AdministrationEmpty(ui(R.string.role_edit_requires_refresh))
        else LinearProgressIndicator(Modifier.fillMaxWidth())
        return
    }
    val existing = known?.firstOrNull { it.id == id }
    if (!creating && existing == null) {
        AdministrationEmpty(ui(R.string.this_role_no_longer_exists))
        return
    }
    var name by rememberSaveable(id) { mutableStateOf(existing?.name.orEmpty()) }
    var color by rememberSaveable(id) { mutableStateOf(existing?.color.orEmpty()) }
    val initial = if (creating) NO_PERMISSIONS else existing?.permissions.complete()
    var permissions by
        rememberSaveable(id, stateSaver = permissionsSaver) { mutableStateOf(initial) }
    var delete by remember { mutableStateOf(false) }
    val changed =
        name != existing?.name.orEmpty() ||
            color != existing?.color.orEmpty() ||
            permissions != initial
    SideEffect { onDirty(changed) }
    val colorValid = color.isEmpty() || HEX_COLOR.matches(color)
    val valid =
        name.trim().isNotEmpty() &&
            name.codePointCount(0, name.length) <= ROLE_NAME_MOST &&
            colorValid
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-role-editor"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item {
            OutlinedTextField(
                name,
                { name = it },
                Modifier.fillMaxWidth().testTag("admin-role-name"),
                label = { Text(ui(R.string.role_name)) },
                singleLine = true,
                enabled = !calls.busy,
                isError = name.isNotEmpty() && name.codePointCount(0, name.length) > ROLE_NAME_MOST,
            )
        }
        item { RoleColorEditor(color, colorValid, !calls.busy) { color = it } }
        item { RolePermissionsEditor(permissions, !calls.busy) { permissions = it } }
        item {
            Button(
                enabled = valid && !calls.busy && (creating || changed),
                onClick = {
                    val operations = scope.session.operations()
                    val colour = color.ifEmpty { null }
                    calls.run(
                        if (creating) ui(R.string.role_created) else ui(R.string.role_saved),
                        done = onSaved,
                    ) {
                        if (creating)
                            operations.createRole(
                                FfiCreateRoleRequest(name.trim(), colour, permissions, null)
                            )
                        else
                            operations.updateRole(
                                id,
                                FfiRoleReplacement(name.trim(), colour, permissions),
                            )
                        definitions.reload()
                    }
                },
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("save-role"),
            ) {
                Text(if (creating) ui(R.string.create_role) else ui(R.string.save_role))
            }
        }
        if (!creating) {
            item {
                SettingsCard {
                    SettingsLink(
                        ui(R.string.people_with_this_role),
                        administrationPeople(scope.holders(id)),
                        Icons.Outlined.PeopleOutline,
                        { openPeople(id) },
                    )
                }
            }
            item {
                OutlinedButton(
                    enabled = !calls.busy,
                    onClick = { delete = true },
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text(ui(R.string.delete_role), color = MaterialTheme.colorScheme.error)
                }
            }
        }
    }
    if (delete)
        AdministrationDelete(
            ui(R.string.delete_named, name),
            ui(R.string.delete_role_confirmation),
            calls.busy,
            { delete = false },
        ) {
            calls.run(
                ui(R.string.role_deleted),
                done = {
                    delete = false
                    onSaved()
                },
            ) {
                scope.session.operations().deleteRole(id)
                definitions.reload()
            }
        }
}

/** Who has one role, with a switch per listed person (`assignRole` / `removeRole`). */
@Composable
internal fun ServerRolePeople(scope: AccountScope, calls: AdminCalls, id: String) {
    val role = scope.roles.firstOrNull { it.id == id }
    var query by rememberSaveable { mutableStateOf("") }
    if (role == null) {
        AdministrationEmpty(ui(R.string.this_role_no_longer_exists))
        return
    }
    val people =
        scope.members.everyone
            .map { it.member }
            .filter { searchFold("${it.name} ${it.username}").contains(searchFold(query)) }
            .sortedWith(
                compareByDescending<com.papo.sdk.generated.FfiMemberItem> { member ->
                        member.roles.any { it.id == id }
                    }
                    .thenBy { it.name.lowercase() }
            )
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-role-people"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        item {
            Text(role.name.orEmpty(), style = MaterialTheme.typography.titleLarge)
            OutlinedTextField(
                query,
                { query = it },
                Modifier.fillMaxWidth().padding(top = 12.dp),
                label = { Text(ui(R.string.search_people)) },
                singleLine = true,
                leadingIcon = { Icon(Icons.Outlined.Search, null) },
            )
        }
        if (people.isEmpty()) item { AdministrationEmpty(ui(R.string.no_matching_people)) }
        items(people, key = { it.id }) { person ->
            val holds = person.roles.any { it.id == id }
            SettingsCard {
                ListItem(
                    headlineContent = { Text(person.name) },
                    supportingContent = {
                        Text(
                            "@${person.username.orEmpty()}${if (person.banned == true) " · ${ui(R.string.banned)}" else ""}"
                        )
                    },
                    leadingContent = { UserAvatar(person.id, person.name) },
                    trailingContent = {
                        Switch(
                            holds,
                            { assigned ->
                                calls.run(
                                    if (assigned) ui(R.string.role_assigned)
                                    else ui(R.string.role_removed)
                                ) {
                                    val operations = scope.session.operations()
                                    if (assigned) operations.assignRole(person.id, id)
                                    else operations.removeRole(person.id, id)
                                }
                            },
                            modifier =
                                Modifier.semantics {
                                    contentDescription =
                                        ui(
                                            R.string.assign_1_s_to_2_s,
                                            role.name.orEmpty(),
                                            person.name,
                                        )
                                },
                            enabled = !calls.busy,
                        )
                    },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                )
            }
        }
    }
}

/**
 * The server's people with Ban and Unban (`setBanned`); the owner and this account have none, as
 * before.
 */
@Composable
internal fun ServerPeople(scope: AccountScope, calls: AdminCalls) {
    var query by rememberSaveable { mutableStateOf("") }
    var selected by remember { mutableStateOf<com.papo.sdk.generated.FfiMemberItem?>(null) }
    val owner = scope.metadata?.server?.ownerId
    val me = scope.account.userId
    val people =
        scope.members.everyone
            .map { it.member }
            .filter { searchFold("${it.name} ${it.username} ${it.id}").contains(searchFold(query)) }
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-people"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        item {
            OutlinedTextField(
                query,
                { query = it },
                Modifier.fillMaxWidth(),
                label = { Text(ui(R.string.search_people)) },
                singleLine = true,
                leadingIcon = { Icon(Icons.Outlined.Search, null) },
            )
        }
        if (people.isEmpty()) item { AdministrationEmpty(ui(R.string.no_matching_people)) }
        items(people, key = { it.id }) { person ->
            val isOwner = person.id == owner
            val banned = person.banned == true
            SettingsCard {
                ListItem(
                    headlineContent = { Text(person.name) },
                    supportingContent = {
                        Text(
                            "@${person.username.orEmpty()}${if (isOwner) " · ${uiLabel("Owner")}" else if (banned) " · ${ui(R.string.banned)}" else ""}"
                        )
                    },
                    leadingContent = { UserAvatar(person.id, person.name) },
                    trailingContent = {
                        if (!isOwner && person.id != me)
                            TextButton(enabled = !calls.busy, onClick = { selected = person }) {
                                Text(
                                    if (banned) uiLabel("Unban") else uiLabel("Ban"),
                                    color =
                                        if (banned) MaterialTheme.colorScheme.primary
                                        else MaterialTheme.colorScheme.error,
                                )
                            }
                    },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                )
            }
        }
    }
    selected?.let { person ->
        val banned = person.banned == true
        AlertDialog(
            onDismissRequest = { if (!calls.busy) selected = null },
            title = {
                Text(ui(if (banned) R.string.unban_person else R.string.ban_person, person.name))
            },
            text = {
                Text(
                    if (banned) ui(R.string.restore_this_person_s_server_access)
                    else ui(R.string.ban_member_confirmation)
                )
            },
            confirmButton = {
                TextButton(
                    enabled = !calls.busy,
                    onClick = {
                        calls.run(
                            if (banned) ui(R.string.person_unbanned)
                            else ui(R.string.person_banned),
                            done = { selected = null },
                        ) {
                            scope.session.operations().setBanned(person.id, !banned)
                        }
                    },
                ) {
                    Text(if (banned) uiLabel("Unban") else uiLabel("Ban"))
                }
            },
            dismissButton = {
                TextButton(enabled = !calls.busy, onClick = { selected = null }) {
                    Text(ui(R.string.cancel))
                }
            },
        )
    }
}

@Composable
private fun RoleColorEditor(
    color: String,
    colorValid: Boolean,
    enabled: Boolean,
    onChange: (String) -> Unit,
) {
    SettingsCard {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SettingsLabel(ui(R.string.color))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ROLE_SWATCHES.forEach { value ->
                    FilterChip(
                        color.equals(value, true),
                        { onChange(value) },
                        label = {
                            Box(Modifier.size(22.dp).background(roleColor(value), CircleShape))
                        },
                        enabled = enabled,
                        modifier =
                            Modifier.semantics {
                                contentDescription = ui(R.string.color_value, value)
                            },
                    )
                }
                FilterChip(
                    color.isEmpty(),
                    { onChange("") },
                    label = { Text(ui(R.string.default_color)) },
                    enabled = enabled,
                )
            }
            OutlinedTextField(
                color,
                onChange,
                Modifier.fillMaxWidth(),
                label = { Text(ui(R.string.hex_color)) },
                placeholder = { Text("#RRGGBB") },
                singleLine = true,
                enabled = enabled,
                isError = !colorValid,
            )
        }
    }
}

@Composable
private fun RolePermissionsEditor(
    permissions: FfiRolePermissions,
    enabled: Boolean,
    onChange: (FfiRolePermissions) -> Unit,
) {
    SettingsCard {
        Column(Modifier.padding(horizontal = 16.dp)) {
            SettingsLabel(ui(R.string.permissions))
            AdministrationToggle(
                ui(R.string.manage_server),
                permissions.manageServer == true,
                enabled,
            ) {
                onChange(permissions.copy(manageServer = it))
            }
            AdministrationToggle(
                ui(R.string.manage_channels),
                permissions.manageChannels == true,
                enabled,
            ) {
                onChange(permissions.copy(manageChannels = it))
            }
            AdministrationToggle(
                ui(R.string.manage_roles),
                permissions.manageRoles == true,
                enabled,
            ) {
                onChange(permissions.copy(manageRoles = it))
            }
            AdministrationToggle(
                ui(R.string.manage_webhooks),
                permissions.manageWebhooks == true,
                enabled,
            ) {
                onChange(permissions.copy(manageWebhooks = it))
            }
            AdministrationToggle(ui(R.string.ban_people), permissions.banMembers == true, enabled) {
                onChange(permissions.copy(banMembers = it))
            }
            AdministrationToggle(
                ui(R.string.pin_messages),
                permissions.pinMessage == true,
                enabled,
            ) {
                onChange(permissions.copy(pinMessage = it))
            }
            AdministrationToggle(
                ui(R.string.mention_everyone),
                permissions.everyoneMessage == true,
                enabled,
            ) {
                onChange(permissions.copy(everyoneMessage = it))
            }
            AdministrationToggle(
                ui(R.string.send_attachments),
                permissions.sendAttachment == true,
                enabled,
            ) {
                onChange(permissions.copy(sendAttachment = it))
            }
        }
    }
}
