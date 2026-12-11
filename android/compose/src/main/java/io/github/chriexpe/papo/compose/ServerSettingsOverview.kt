@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiServerCapabilities
import dev.chrisbanes.haze.hazeSource

@Composable
internal fun ServerSettingsOverview(
    scope: AccountScope,
    identity: ServerIdentity,
    can: FfiServerCapabilities?,
    query: String,
    onQuery: (String) -> Unit,
    openHit: (ServerSettingHit) -> Unit,
    open: (ServerPage) -> Unit,
) {
    val server = scope.metadata?.server
    val people = server?.memberCount?.toInt() ?: scope.members.everyone.size
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("server-settings-overview"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item { ServerSettingsSearchField(query, onQuery) }
        if (query.isNotBlank()) {
            serverSettingsResults(serverSettingHits(scope, can), query, openHit)
            return@LazyColumn
        }
        item {
            SettingsCard {
                Row(
                    Modifier.fillMaxWidth().padding(16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    ServerIcon(identity.name, identity.icon)
                    Column {
                        Text(identity.name, style = MaterialTheme.typography.titleMedium)
                        Text(
                            "${if (server?.public != false) ui(R.string.public_server_label) else ui(R.string.private_server_label)} · ${administrationPeople(people)}",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }
        if (can != null && ServerPage.General.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("General"),
                        ui(R.string.name_picture_and_server_access),
                        Icons.Outlined.Settings,
                        { open(ServerPage.General) },
                    )
                }
            }
        if (can != null && ServerPage.Channels.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("Channels"),
                        ui(
                            R.string.label_1_s_channels_and_categories,
                            scope.channels.rows.items.size,
                        ),
                        Icons.Outlined.Tag,
                        { open(ServerPage.Channels) },
                    )
                }
            }
        if (can != null && ServerPage.Roles.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("Roles"),
                        ui(
                            R.string.roles_summary,
                            uiQuantity(R.plurals.role_count, scope.roles.size),
                        ),
                        Icons.Outlined.Badge,
                        { open(ServerPage.Roles) },
                    )
                }
            }
        if (can != null && ServerPage.People.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("People"),
                        ui(R.string.server_access_and_moderation),
                        Icons.Outlined.PeopleOutline,
                        { open(ServerPage.People) },
                    )
                }
            }
        if (can != null && ServerPage.Stickers.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("Stickers"),
                        uiQuantity(R.plurals.server_sticker_count, scope.emojis.size),
                        Icons.Outlined.EmojiEmotions,
                        { open(ServerPage.Stickers) },
                    )
                }
            }
        if (can != null && ServerPage.Webhooks.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        ui(R.string.webhooks),
                        ui(R.string.webhooks_summary),
                        Icons.Outlined.Webhook,
                        { open(ServerPage.Webhooks) },
                    )
                }
            }
        if (can != null && ServerPage.Audit.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("Audit"),
                        ui(R.string.who_changed_what),
                        Icons.Outlined.History,
                        { open(ServerPage.Audit) },
                    )
                }
            }
    }
}
