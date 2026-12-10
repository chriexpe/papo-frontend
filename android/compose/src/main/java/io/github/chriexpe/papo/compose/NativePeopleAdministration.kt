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
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.administrationPersonMatches
import com.papo.sdk.generated.administrationSearchFold
import dev.chrisbanes.haze.hazeSource

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativePeopleAdministration(
    self: String,
    members: List<NativeAdministrationPersonDisplay>?,
    ui: NativeAdministrationPageDisplay,
    avatar: @Composable (String, String) -> Unit,
    onBan: (String, Boolean, () -> Unit) -> Unit,
) {
    var query by rememberSaveable { mutableStateOf("") }
    var selected by remember { mutableStateOf<NativeAdministrationPersonDisplay?>(null) }
    val folded = administrationSearchFold(query)
    val people =
        members.orEmpty().filter {
            administrationPersonMatches(
                it.id,
                administrationSearchFold(it.name),
                administrationSearchFold(it.username),
                folded,
            )
        }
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
        if (people.isEmpty() && members != null && !ui.loading)
            item { AdministrationEmpty(ui(R.string.no_matching_people)) }
        items(people, key = { it.id }) { person ->
            SettingsCard {
                ListItem(
                    headlineContent = { Text(person.name) },
                    supportingContent = {
                        Text(
                            "@${person.username}${if(person.owner == true) " · ${uiLabel("Owner")}" else if(person.banned == true) " · ${ui(R.string.banned)}" else ""}"
                        )
                    },
                    leadingContent = { avatar(person.id, person.name) },
                    trailingContent = {
                        if (person.canBan && person.id != self && person.banned != null)
                            TextButton(
                                enabled = !ui.busy && ui.canSubmit,
                                onClick = { selected = person },
                            ) {
                                Text(
                                    if (person.banned == true) uiLabel("Unban") else uiLabel("Ban"),
                                    color =
                                        if (person.banned == true) MaterialTheme.colorScheme.primary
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
        AlertDialog(
            onDismissRequest = { if (!ui.busy) selected = null },
            title = {
                Text(
                    ui(
                        if (person.banned == true) R.string.unban_person else R.string.ban_person,
                        person.name,
                    )
                )
            },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        if (person.banned == true) ui(R.string.restore_this_person_s_server_access)
                        else ui(R.string.ban_member_confirmation)
                    )
                    if (ui.error.isNotBlank())
                        Text(ui.error, color = MaterialTheme.colorScheme.error)
                }
            },
            confirmButton = {
                TextButton(
                    enabled = !ui.busy && ui.canSubmit,
                    onClick = {
                        onBan(person.id, person.banned != true) {
                            selected = null
                        }
                    },
                ) {
                    Text(if (person.banned == true) uiLabel("Unban") else uiLabel("Ban"))
                }
            },
            dismissButton = {
                TextButton(enabled = !ui.busy, onClick = { selected = null }) {
                    Text(ui(R.string.cancel))
                }
            },
        )
    }
}
