package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.ServerListState
import com.papo.sdk.generated.*
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** The original server list and Forget control, backed by the applied SDK registry. */
@Composable
internal fun SdkServerList(
    client: FfiClient,
    registry: ServerListState,
    selectedServer: String?,
    directCount: Int?,
    notificationCount: Int?,
    onAdd: () -> Unit,
    onSelect: (FfiSavedServer) -> Unit,
    onDirect: () -> Unit,
    onNotifications: () -> Unit,
    onDemo: () -> Unit,
    serverImage: @Composable (FfiSession?, FfiAdmittedServer?, String, Modifier) -> Unit,
) {
    var forgetting by remember { mutableStateOf<Pair<FfiSavedServer, String>?>(null) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    forgetting?.let { (server, name) ->
        AlertDialog(
            onDismissRequest = { if (!busy) forgetting = null },
            title = { Text(ui(R.string.forget_server_title, name)) },
            text = {
                Column {
                    Text(ui(R.string.forget_server_description))
                    if (error.isNotEmpty()) Text(error, color = MaterialTheme.colorScheme.error)
                }
            },
            confirmButton = {
                TextButton(
                    enabled = !busy,
                    onClick = {
                        busy = true
                        error = ""
                        scope.launch {
                            try {
                                client.removeServer(server.id)
                                forgetting = null
                            } catch (cancelled: CancellationException) {
                                throw cancelled
                            } catch (_: Exception) {
                                error = ui(R.string.forget_server_failed)
                            } finally {
                                busy = false
                            }
                        }
                    },
                ) {
                    Text(ui(R.string.forget_server), color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = {
                TextButton(enabled = !busy, onClick = { forgetting = null }) {
                    Text(ui(R.string.cancel))
                }
            },
        )
    }
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).statusBarsPadding(),
        contentPadding =
            PaddingValues(
                LocalUiDimensions.current.screenPadding,
                LocalUiDimensions.current.screenPadding,
                LocalUiDimensions.current.screenPadding,
                140.dp,
            ),
        verticalArrangement = Arrangement.spacedBy(LocalUiDimensions.current.contentGap),
    ) {
        item {
            Row(
                Modifier.fillMaxWidth().testTag("global-actions"),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                GlobalAction(
                    ui(R.string.direct_messages),
                    Icons.Outlined.ChatBubbleOutline,
                    directCount,
                    onDirect,
                    Modifier.weight(1f),
                )
                GlobalAction(
                    ui(R.string.notifications),
                    Icons.Outlined.NotificationsNone,
                    notificationCount,
                    onNotifications,
                    Modifier.weight(1f),
                )
            }
        }
        item {
            Text(
                ui(R.string.your_servers),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 16.dp, start = 8.dp, bottom = 4.dp),
            )
        }
        items(registry.servers.items, key = { it.id }) { server ->
            val account = shownAccount(registry.accounts.items, server.id)
            SdkVisibleServer(client, account) { session, metadata ->
                val name = metadata?.name ?: server.address
                DensityListItem(
                    headlineContent = { Text(name, fontWeight = FontWeight.SemiBold) },
                    supportingContent = {
                        Text(server.address, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    },
                    leadingContent = { serverImage(session, metadata, name, Modifier) },
                    trailingContent = {
                        SdkServerEntryActions(server, name, selectedServer == server.id) {
                            error = ""
                            forgetting = server to name
                        }
                    },
                    modifier =
                        Modifier.clip(RoundedCornerShape(22.dp))
                            .background(MaterialTheme.colorScheme.surface)
                            .clickable { onSelect(server) },
                )
            }
        }
        items(registry.removals.items, key = { "removal-${it.id}" }) { job ->
            SdkRemovalStatus(client, job)
        }
        item {
            OutlinedButton(
                onClick = onAdd,
                modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp),
            ) {
                Icon(Icons.Outlined.Add, null)
                Spacer(Modifier.width(8.dp))
                Text(ui(R.string.add_server))
            }
        }
        item {
            TextButton(onClick = onDemo, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
                Text(ui(R.string.explore_demo))
            }
        }
    }
}

@Composable
internal fun SdkServerEntryActions(
    server: FfiSavedServer,
    name: String,
    active: Boolean,
    onForget: () -> Unit,
) {
    var expanded by remember(server.id) { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        if (active) Icon(Icons.Outlined.CheckCircle, null, tint = MaterialTheme.colorScheme.primary)
        Box {
            IconButton(
                onClick = { expanded = true },
                modifier = Modifier.testTag("server-actions-${server.address}"),
            ) {
                Icon(Icons.Outlined.MoreVert, ui(R.string.server_actions_named, name))
            }
            DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
                DropdownMenuItem(
                    text = { Text(ui(R.string.forget_server)) },
                    leadingIcon = { Icon(Icons.Outlined.DeleteOutline, null) },
                    onClick = {
                        expanded = false
                        onForget()
                    },
                )
            }
        }
    }
}
