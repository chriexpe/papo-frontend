@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ArrowBack
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.*
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch

/**
 * Global rows keep the SDK's order and original session; filtering is native search presentation.
 * Navigation/profile/options callbacks adopt an independent owner of that exact session.
 */
@Composable
internal fun GlobalDirectMessages(
    client: FfiClient,
    onBack: () -> Unit,
    openConversation: (FfiSession, String, FfiTimelineOpen?) -> Unit,
    avatar: @Composable (FfiSession, FfiDirectMessageItem, Modifier) -> Unit,
    onProfile: (FfiSession, String) -> Unit,
    onOptions: (FfiSession, String) -> Unit,
    badges: @Composable (FfiSession) -> (String) -> FfiChannelBadges?,
) {
    val owner = LocalLifecycleOwner.current
    val registry = remember(client, owner) { ServerListState() }
    var wakeup by remember(client, owner) { mutableStateOf(0) }
    var failed by remember(client) { mutableStateOf(false) }
    var sessions by remember(client) { mutableStateOf(emptyList<FfiSession>()) }
    var opening by remember(client) { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    fun capture(source: FfiSession, generation: ULong): FfiSession? {
        var original: FfiSession? = null
        return try {
            // The generated converter retains the original native handle under its call guard.
            // Resolving client.session here could silently choose a replacement incarnation.
            original = FfiConverterTypeFfiSession.lift(FfiConverterTypeFfiSession.lower(source))
            if (original.isClosed() || original.generation() != generation) {
                original.close()
                failed = true
                null
            } else original
        } catch (_: Exception) {
            original?.close()
            failed = true
            null
        }
    }
    DisposableEffect(client, owner, registry) {
        val accounts =
            client
                .serverListDeliveries()
                .collectWhileActive(owner, onFailure = { failed = true }, apply = registry::apply)
        val changes =
            sdkObservation(
                    open = { client.observeSessionChanges() },
                    next = { it.next().takeIf { next -> next } },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(owner, onFailure = { failed = true }) { wakeup++ }
        onDispose {
            accounts.cancel()
            changes.cancel()
            registry.close()
        }
    }
    val identities = registry.accounts.items.map { it.id }
    LaunchedEffect(client, identities, wakeup) {
        // Restoration can finish in any order. Resolve only after the SDK's session-map wakeup;
        // an unavailable account stays absent instead of borrowing another account's transport.
        val acquired = identities.mapNotNull { account ->
            try {
                client.session(account)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: FfiException) {
                null
            }
        }
        try {
            sessions = acquired
            awaitCancellation()
        } finally {
            sessions = emptyList()
            acquired.forEach { it.close() }
        }
    }
    val rows = remember(sessions, owner) { SdkList<FfiDirectMessageItem>() }
    DisposableEffect(sessions, owner, rows) {
        val original = sessions
        val observation =
            sdkObservation(
                    open = { observeDirectMessages(original) },
                    initial = {
                        listOf<FfiDirectMessageDiff>(
                            FfiDirectMessageDiff.Reset(it.snapshot().items)
                        )
                    },
                    next = { it.next()?.diffs },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(owner, onFailure = { failed = true }) {
                    rows.apply(it, FfiDirectMessageDiff::asListEdit)
                }
        onDispose {
            observation.cancel()
            rows.reset(emptyList())
        }
    }
    val serverNames = sessions.associate { source ->
        key(source) {
            val metadata = remember { mutableStateOf<FfiServerMetadata?>(null) }
            DisposableEffect(source, owner) {
                val observation =
                    sdkObservation(
                            open = { source.observeServerMetadata() },
                            initial = { it.snapshot() },
                            next = { it.next() },
                            cancel = { it.cancel() },
                        )
                        .collectWhileActive(owner, onFailure = { failed = true }) {
                            metadata.value = it
                        }
                onDispose { observation.cancel() }
            }
            source.account() to metadata.value?.server?.name
        }
    }
    val badgeReaders = sessions.associateWith { source -> key(source) { badges(source) } }
    BackHandler(onBack = onBack)
    Column(Modifier.fillMaxSize().testTag("global-direct-messages")) {
        Row(
            Modifier.fillMaxWidth().statusBarsPadding().padding(12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            GlassPill {
                IconButton(onClick = onBack) {
                    Icon(Icons.Outlined.ArrowBack, ui(R.string.back_to_servers))
                }
            }
            Text(ui(R.string.direct_messages), style = MaterialTheme.typography.headlineSmall)
        }
        OutlinedTextField(
            query,
            { query = it },
            Modifier.fillMaxWidth()
                .padding(horizontal = 20.dp, vertical = 8.dp)
                .testTag("direct-search"),
            placeholder = { Text(ui(R.string.search_names_or_servers)) },
            singleLine = true,
            leadingIcon = { Icon(Icons.Outlined.Search, null) },
            trailingIcon = {
                if (query.isNotBlank())
                    IconButton(onClick = { query = "" }) {
                        Icon(Icons.Outlined.Close, ui(R.string.clear_direct_search))
                    }
            },
        )
        if (failed)
            Text(
                ui(R.string.conversation_unavailable),
                Modifier.padding(20.dp),
                color = MaterialTheme.colorScheme.error,
            )
        val visible =
            rows.items.filter { row ->
                val address =
                    registry.servers.items
                        .firstOrNull { it.id == row.account.serverId }
                        ?.address
                        .orEmpty()
                listOf(
                        row.nickname.orEmpty(),
                        row.username.orEmpty(),
                        serverNames[row.account].orEmpty(),
                        address,
                    )
                    .any { it.contains(query.trim(), ignoreCase = true) }
            }
        LazyColumn(
            Modifier.weight(1f).testTag("global-direct-list"),
            contentPadding = PaddingValues(12.dp, 8.dp, 12.dp, 140.dp),
        ) {
            if (visible.isEmpty() && !failed)
                item {
                    EmptyState(
                        ui(
                            if (query.isBlank()) R.string.no_direct_messages_yet
                            else R.string.no_matching_conversations
                        ),
                        ui(
                            if (query.isBlank()) R.string.direct_messages_empty_description
                            else R.string.search_by_nickname_username_or_server_name
                        ),
                    )
                }
            items(
                visible,
                key = { "${it.account.serverId}/${it.account.userId}/${it.channelId}" },
            ) { row ->
                val source = sessions.firstOrNull { it.account() == row.account }
                if (source != null) {
                    val evidence = badgeReaders[source]?.invoke(row.channelId)
                    DirectMessageRow(
                        id = "${row.account.serverId}/${row.account.userId}/${row.channelId}",
                        name = row.nickname ?: row.username ?: row.userId,
                        serverName =
                            serverNames[row.account]
                                ?: registry.servers.items
                                    .firstOrNull { it.id == row.account.serverId }
                                    ?.address,
                        unread = evidence?.hasUnread == true,
                        avatar = { avatar(source, row, it) },
                        badges = {
                            val count = evidence?.mentionCount?.badgeLabel()
                            if (count != null) Badge { Text(count) }
                            else if (evidence?.hasUnread == true)
                                Box(
                                    Modifier.size(8.dp)
                                        .background(MaterialTheme.colorScheme.primary, CircleShape)
                                )
                            else Icon(Icons.Outlined.ChevronRight, null)
                        },
                        onProfile = {
                            capture(source, row.generation)?.let { onProfile(it, row.userId) }
                        },
                        onOptions = {
                            capture(source, row.generation)?.let { onOptions(it, row.channelId) }
                        },
                        onOpen = {
                            if (!opening) {
                                val destination = capture(source, row.generation)
                                if (destination != null) {
                                    opening = true
                                    scope.launch(start = CoroutineStart.UNDISPATCHED) {
                                        var transferred = false
                                        try {
                                            destination.makeActive()
                                            client.rememberChannel(row.account, row.channelId)
                                            client.rememberPlace(
                                                FfiLastPlace.Direct(
                                                    FfiLastConversation(row.account, row.channelId)
                                                )
                                            )
                                            if (
                                                destination.isClosed() ||
                                                    destination.generation() != row.generation
                                            ) {
                                                failed = true
                                                return@launch
                                            }
                                            transferred = true
                                            openConversation(destination, row.channelId, null)
                                        } catch (cancellation: CancellationException) {
                                            throw cancellation
                                        } catch (_: Exception) {
                                            failed = true
                                        } finally {
                                            if (!transferred) destination.close()
                                            opening = false
                                        }
                                    }
                                }
                            }
                        },
                    )
                }
            }
        }
    }
}
