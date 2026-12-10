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
import com.papo.sdk.generated.administrationPersonMatches
import com.papo.sdk.generated.administrationSearchFold
import dev.chrisbanes.haze.hazeSource

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeRoleMembershipAdministration(
    role: NativeAdministrationRoleDisplay?,
    members: List<NativeAdministrationPersonDisplay>?,
    ui: NativeAdministrationPageDisplay,
    avatar: @Composable (String, String) -> Unit,
    id: String,
    onAssign: (String, Boolean) -> Unit,
) {
    var query by rememberSaveable { mutableStateOf("") }
    if (role == null) {
        if (!ui.loading && ui.error.isBlank())
            AdministrationEmpty(ui(R.string.this_role_no_longer_exists))
        return
    }
    val folded = administrationSearchFold(query)
    val people =
        members
            .orEmpty()
            .filter {
                administrationPersonMatches(
                    it.id,
                    administrationSearchFold(it.name),
                    administrationSearchFold(it.username),
                    folded,
                )
            }
            .sortedWith(
                compareByDescending<NativeAdministrationPersonDisplay> { id in it.roles }
                    .thenBy { it.name.lowercase() }
            )
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-role-people"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        item {
            Text(role.name, style = MaterialTheme.typography.titleLarge)
            OutlinedTextField(
                query,
                { query = it },
                Modifier.fillMaxWidth().padding(top = 12.dp),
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
                            "@${person.username}${if(person.banned == true) " · ${ui(R.string.banned)}" else ""}"
                        )
                    },
                    leadingContent = { avatar(person.id, person.name) },
                    trailingContent = {
                        Switch(
                            id in person.roles,
                            { assigned ->
                                onAssign(person.id, assigned)
                            },
                            modifier =
                                Modifier.semantics {
                                    contentDescription =
                                        ui(R.string.assign_1_s_to_2_s, role.name, person.name)
                                },
                            enabled = !ui.busy && ui.canSubmit,
                        )
                    },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                )
            }
        }
    }
}
