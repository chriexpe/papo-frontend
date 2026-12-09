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
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.ServerListState
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation
import dev.chrisbanes.haze.hazeSource

/**
 * The existing server-list layout consumes the SDK's three atomic lists without a second registry.
 */
@Composable
internal fun SdkServerList(
    client: FfiClient,
    registry: ServerListState,
    selectedServer: String?,
    directCount: Int,
    notificationCount: Int,
    onAdd: () -> Unit,
    onSelect: (FfiSavedServer, FfiSavedAccount?) -> Unit,
    onDirect: () -> Unit,
    onNotifications: () -> Unit,
    onDemo: () -> Unit,
    serverImage: @Composable (FfiSession?, FfiAdmittedServer?, String, Modifier) -> Unit,
) {
    var confirmation by remember { mutableStateOf<RemovalConfirmation?>(null) }
    confirmation?.let { target ->
        SdkRemovalConfirmation(client, target) { confirmation = null }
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
            val account =
                remember(server.id, registry.version) {
                    shownAccount(registry.accounts.items, server.id)
                }
            SdkServerEntry(
                client = client,
                server = server,
                account = account,
                selected = selectedServer == server.id,
                onSelect = { onSelect(server, account) },
                onRemove = { confirmation = it },
                serverImage = serverImage,
            )
        }
        items(registry.removals.items, key = { "removal/${it.id}" }) { job ->
            SdkRemovalProgress(client, job)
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

/**
 * Only visible rows observe display metadata; restoring another account cannot hold this row up.
 */
@Composable
private fun SdkServerEntry(
    client: FfiClient,
    server: FfiSavedServer,
    account: FfiSavedAccount?,
    selected: Boolean,
    onSelect: () -> Unit,
    onRemove: (RemovalConfirmation) -> Unit,
    serverImage: @Composable (FfiSession?, FfiAdmittedServer?, String, Modifier) -> Unit,
) {
    var session by remember(client, account?.id) { mutableStateOf<FfiSession?>(null) }
    var metadata by remember(client, account?.id) { mutableStateOf<FfiAdmittedServer?>(null) }
    var error by remember(client, account?.id) { mutableStateOf("") }
    val lifecycle = LocalLifecycleOwner.current
    DisposableEffect(client, account?.id, lifecycle) {
        val collection = account?.let { saved ->
            sdkObservation(
                    open = { client.observeSessionChanges() },
                    next = { if (it.next()) Unit else null },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(
                    lifecycle,
                    onFailure = { error = accountFailureMessage(it) },
                    apply = {
                        if (session?.isClosed() != false) {
                            session =
                                try {
                                    client.session(saved.id)
                                } catch (_: FfiException.Unverified) {
                                    null
                                } catch (_: FfiException.NotFound) {
                                    null
                                }
                        }
                    },
                )
        }
        onDispose { collection?.cancel() }
    }
    DisposableEffect(session) {
        val original = session
        onDispose { original?.close() }
    }
    DisposableEffect(session, lifecycle) {
        metadata = null
        val original = session
        val collection = original?.let {
            sdkObservation(
                    open = { it.observeServerMetadata() },
                    initial = { it.snapshot() },
                    next = { it.next() },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(
                    lifecycle,
                    onFailure = { error = accountFailureMessage(it) },
                    apply = { metadata = it.server },
                )
        }
        onDispose { collection?.cancel() }
    }
    val name = metadata?.name ?: server.address
    var expanded by remember(server.id) { mutableStateOf(false) }
    DensityListItem(
        headlineContent = { Text(name, fontWeight = FontWeight.SemiBold) },
        supportingContent = {
            Column {
                Text(server.address, maxLines = 1, overflow = TextOverflow.Ellipsis)
                account?.let { Text(it.displayName ?: it.username) }
                if (error.isNotBlank()) Text(error, color = MaterialTheme.colorScheme.error)
            }
        },
        leadingContent = {
            serverImage(
                session,
                metadata,
                name,
                Modifier.size(48.dp).clip(RoundedCornerShape(16.dp)),
            )
        },
        trailingContent = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (selected)
                    Icon(Icons.Outlined.CheckCircle, null, tint = MaterialTheme.colorScheme.primary)
                Box {
                    IconButton(
                        onClick = { expanded = true },
                        modifier = Modifier.testTag("server-actions-${server.id}"),
                    ) {
                        Icon(Icons.Outlined.MoreVert, ui(R.string.server_actions_named, name))
                    }
                    DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
                        account?.let {
                            DropdownMenuItem(
                                text = { Text(ui(R.string.sign_out)) },
                                onClick = {
                                    expanded = false
                                    onRemove(RemovalConfirmation.Account(it, signOut = true))
                                },
                            )
                            DropdownMenuItem(
                                text = { Text(ui(R.string.sdk_remove_account)) },
                                onClick = {
                                    expanded = false
                                    onRemove(RemovalConfirmation.Account(it, signOut = false))
                                },
                            )
                        }
                        DropdownMenuItem(
                            text = { Text(ui(R.string.forget_server)) },
                            onClick = {
                                expanded = false
                                onRemove(RemovalConfirmation.Server(server))
                            },
                        )
                    }
                }
            }
        },
        modifier =
            Modifier.clip(RoundedCornerShape(22.dp))
                .background(MaterialTheme.colorScheme.surface)
                .clickable(onClick = onSelect),
    )
}
