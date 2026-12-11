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
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.hazeSource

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
