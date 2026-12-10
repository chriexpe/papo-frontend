@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.hazeSource

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeServerSettingsOverview(
    server: NativeAdministrationServerDisplay,
    channels: List<NativeAdministrationChannelDisplay>,
    query: String,
    onQuery: (String) -> Unit,
    open: (String, String) -> Unit,
) {
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("server-settings-overview"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item {
            OutlinedTextField(
                query,
                onQuery,
                Modifier.fillMaxWidth().testTag("server-settings-search"),
                singleLine = true,
                placeholder = { Text(ui(R.string.search_server_settings)) },
                leadingIcon = { Icon(Icons.Outlined.Search, null) },
                trailingIcon = {
                    if (query.isNotBlank())
                        IconButton(onClick = { onQuery("") }) {
                            Icon(Icons.Outlined.Close, ui(R.string.clear_server_settings_search))
                        }
                },
                shape = RoundedCornerShape(28.dp),
            )
        }
        if (query.isNotBlank()) {
            val words = searchFold(query).trim().split(Regex("\\s+")).filter { it.isNotBlank() }
            val matches =
                nativeServerSettingEntries(server, channels).filter { entry ->
                    val text =
                        searchFold(
                            "${entry.title} ${entry.page} ${entry.summary} ${entry.keywords}"
                        )
                    words.all(text::contains)
                }
            items(matches, key = { "${it.page}/${it.id}" }) { entry ->
                SettingsCard {
                    SettingsLink(
                        entry.title,
                        entry.summary,
                        Icons.Outlined.Tune,
                        { open(entry.page, entry.id) },
                    )
                }
            }
            if (matches.isEmpty())
                item {
                    Text(
                        ui(R.string.no_matching_settings),
                        Modifier.padding(16.dp),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
        } else {
            item {
                SettingsCard {
                    Row(
                        Modifier.fillMaxWidth().padding(16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                    ) {
                        server.icon(Modifier)
                        Column {
                            Text(server.name, style = MaterialTheme.typography.titleMedium)
                            Text(
                                server.summary,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
            val p = server.capabilities
            if (p.manageServer == true)
                item {
                    SettingsCard {
                        SettingsLink(
                            uiLabel("General"),
                            ui(R.string.name_picture_and_server_access),
                            Icons.Outlined.Settings,
                            { open("General", "") },
                        )
                    }
                }
            if (p.manageChannels == true)
                item {
                    SettingsCard {
                        SettingsLink(
                            uiLabel("Channels"),
                            server.channelSummary,
                            Icons.Outlined.Tag,
                            { open("Channels", "") },
                        )
                    }
                }
            if (p.manageRoles == true)
                item {
                    SettingsCard {
                        SettingsLink(
                            uiLabel("Roles"),
                            server.roleSummary,
                            Icons.Outlined.Badge,
                            { open("Roles", "") },
                        )
                    }
                }
            if (p.manageWebhooks == true)
                item {
                    SettingsCard {
                        SettingsLink(
                            ui(R.string.webhooks),
                            ui(R.string.webhooks_summary),
                            Icons.Outlined.Webhook,
                            { open("Webhooks", "") },
                        )
                    }
                }
            if (p.canBanMembers == true)
                item {
                    SettingsCard {
                        SettingsLink(
                            uiLabel("People"),
                            ui(R.string.server_access_and_moderation),
                            Icons.Outlined.PeopleOutline,
                            { open("People", "") },
                        )
                    }
                }
            if (p.manageServer == true) {
                item {
                    SettingsCard {
                        SettingsLink(
                            uiLabel("Stickers"),
                            server.stickerSummary,
                            Icons.Outlined.EmojiEmotions,
                            { open("Stickers", "") },
                        )
                    }
                }
                item {
                    SettingsCard {
                        SettingsLink(
                            uiLabel("Audit"),
                            ui(R.string.who_changed_what),
                            Icons.Outlined.History,
                            { open("Audit", "") },
                        )
                    }
                }
            }
        }
    }
}
