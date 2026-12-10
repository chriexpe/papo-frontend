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
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.hazeSource

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeRoleAdministrationList(
    roles: List<NativeAdministrationRoleDisplay>,
    people: List<NativeAdministrationPersonDisplay>?,
    ui: NativeAdministrationPageDisplay,
    open: (String, String) -> Unit,
) {
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-roles"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Button(enabled = !ui.busy && ui.canSubmit, onClick = { open("New role", "") }) {
                Icon(Icons.Outlined.Add, null)
                Text(ui(R.string.create_role))
            }
        }
        if (roles.isEmpty() && !ui.loading && ui.error.isBlank())
            item {
                AdministrationEmpty(
                    ui(R.string.no_roles_yet_roles_control_permissions_and_nickname_colors)
                )
            }
        items(roles, key = { it.id }) { role ->
            SettingsCard {
                SettingsLink(
                    role.name,
                    people
                        ?.let {
                            administrationPeople(it.count { person -> role.id in person.roles })
                        }
                        .orEmpty(),
                    Icons.Outlined.Badge,
                    { open("Role/${role.id}", "") },
                    leading = {
                        Box(
                            Modifier.size(20.dp)
                                .background(nativeAdministrationRoleColor(role.color), CircleShape)
                        )
                    },
                )
            }
        }
    }
}
