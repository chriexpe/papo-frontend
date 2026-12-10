package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation
import com.papo.sdk.serverListDeliveries
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

private class InboxDisplay(
    val page: SdkInboxPage,
    val name: String,
    val channels: SdkChannelLists,
    val members: List<FfiMemberItem>,
)

private data class InboxDisplayRow(val source: InboxDisplay, val row: SdkInboxRow)

/**
 * Original global inbox with independent exact-account pages and explicit read acknowledgements.
 */
@Composable
internal fun SdkGlobalNotifications(
    client: FfiClient,
    onBack: () -> Unit,
    onOpen: (FfiSession, SdkConversationTarget, FfiTimelineOpen?) -> Unit,
) {
    val state = remember(client) { SdkInboxState(client) }
    val lifecycle = LocalLifecycleOwner.current
    val snackbar = remember { SnackbarHostState() }
    DisposableEffect(state, lifecycle) {
        val registry =
            client.serverListDeliveries().collectWhileActive(
                lifecycle,
                onFailure = { state.error = ui(R.string.inbox_load_failed) },
            ) {
                state.registry.apply(it)
                state.loaded = true
                state.error = ""
                state.synchronize()
            }
        val sessions =
            sdkObservation(
                    open = { client.observeSessionChanges() },
                    next = { if (it.next()) Unit else null },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(
                    lifecycle,
                    onFailure = { state.error = ui(R.string.inbox_load_failed) },
                ) {
                    state.synchronize()
                }
        onDispose {
            registry.cancel()
            sessions.cancel()
        }
    }
    DisposableEffect(state) {
        onDispose { CoroutineScope(Dispatchers.Main.immediate).launch { state.close() } }
    }
    LaunchedEffect(state.message) {
        val message = state.message
        if (message.isNotBlank()) {
            snackbar.showSnackbar(message)
            if (state.message == message) state.message = ""
        }
    }
    BackHandler(onBack = onBack)
    val sources =
        state.pages.values.toList().map { page ->
            key(page) { rememberInboxDisplay(page) }
        }
    val rows =
        sources
            .flatMap { source -> source.page.rows.map { InboxDisplayRow(source, it) } }
            .sortedWith(
                compareByDescending<InboxDisplayRow> { it.row.at }
                    .thenBy { it.source.page.server.address }
                    .thenByDescending { it.row.value.id }
            )
    val unread = rows.count { it.row.read == false }
    val marking = sources.any { it.page.reading.isNotEmpty() }
    Box(Modifier.fillMaxSize().testTag("global-notifications")) {
        Column(Modifier.fillMaxSize()) {
            GlobalHeader(ui(R.string.notifications), onBack) {
                IconButton(
                    onClick = state::markLoaded,
                    enabled = unread > 0 && sources.none { it.page.busy },
                    modifier =
                        Modifier.testTag("mark-loaded-notifications").semantics {
                            contentDescription = uiQuantity(R.plurals.inbox_mark_loaded, unread)
                        },
                ) {
                    if (marking) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                    else Icon(Icons.Outlined.DoneAll, null)
                }
            }
            if (!state.loaded || sources.any { it.page.loading })
                LinearProgressIndicator(Modifier.fillMaxWidth().padding(horizontal = 20.dp))
            LazyColumn(
                Modifier.weight(1f).hazeSource(LocalHaze.current).testTag("notification-list"),
                contentPadding = PaddingValues(12.dp, 8.dp, 12.dp, 140.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (state.error.isNotBlank())
                    item { Text(state.error, color = MaterialTheme.colorScheme.error) }
                if (
                    state.loaded &&
                        rows.isEmpty() &&
                        state.failures.isEmpty() &&
                        state.error.isBlank() &&
                        sources.none { it.page.loading || it.page.error.isNotBlank() }
                )
                    item {
                        EmptyState(
                            ui(R.string.all_quiet_for_now),
                            ui(R.string.notifications_from_your_signed_in_servers_will_appear_here),
                        )
                    }
                items(rows, key = { "${it.source.page.account.id}/${it.row.value.id}" }) { entry ->
                    val source = entry.source
                    val page = source.page
                    val row = entry.row
                    val conversation = row.value.channelId?.let(source.channels::resolve)
                    val canOpen = conversation != null && page.canOpen(row)
                    val author = sdkAuthorName(row.presentation.author, source.members)
                    CompositionLocalProvider(
                        LocalSdkSessionOwner provides page.owner,
                        LocalViewModelStoreOwner provides page.owner,
                    ) {
                        SdkInboxRowContent(
                            "${page.account.id.serverId}-${page.account.id.userId}-${row.value.id}",
                            source.name,
                            author,
                            conversation?.title.orEmpty(),
                            sdkSnippetText(row.presentation.snippet, source.members),
                            row.at,
                            row.read,
                            page.busy,
                            canOpen,
                            avatar = {
                                if (row.presentation.avatar != null)
                                    SdkAvatar(page.owner, row.presentation.avatar, author)
                                else Icon(Icons.Outlined.NotificationsNone, null)
                            },
                            onRead = { page.markRead(listOf(row)) },
                            onOpen = { page.open(row, conversation, onOpen) },
                        )
                    }
                }
                items(
                    state.registry.accounts.items.filter { it.id in state.failures },
                    key = { "unavailable/${it.id}" },
                ) { account ->
                    Column(
                        Modifier.fillMaxWidth().padding(12.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            state.registry.servers.items
                                .firstOrNull { it.id == account.id.serverId }
                                ?.address
                                .orEmpty(),
                            style = MaterialTheme.typography.labelLarge,
                        )
                        Text(
                            state.failures[account.id].orEmpty(),
                            color = MaterialTheme.colorScheme.error,
                        )
                        TextButton(onClick = { state.retry(account) }) { Text(ui(R.string.retry)) }
                    }
                }
                items(
                    sources.filter { it.page.cursor != null || it.page.error.isNotBlank() },
                    key = { "page/${it.page.account.id}" },
                ) { source ->
                    InboxPageFooter(source)
                }
            }
        }
        SnackbarHost(
            snackbar,
            Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(12.dp),
        )
    }
}

@Composable
private fun rememberInboxDisplay(page: SdkInboxPage): InboxDisplay {
    val owner = page.owner
    val lists = rememberSdkChannelLists(owner, onFailure = {}, onEnded = {})
    val members = rememberSdkMembers(owner)
    var metadata by remember(owner) { mutableStateOf<FfiServerMetadata?>(null) }
    SdkSessionObservation(
        owner,
        remember(owner) {
            sdkObservation(
                open = { owner.session.observeServerMetadata() },
                initial = { it.snapshot() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        },
        onFailure = { metadata = null },
        apply = { metadata = it },
    )
    return InboxDisplay(page, metadata?.server?.name ?: page.server.address, lists, members.items)
}

@Composable
private fun InboxPageFooter(source: InboxDisplay) {
    val page = source.page
    Column(
        Modifier.fillMaxWidth().padding(12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(source.name, style = MaterialTheme.typography.labelLarge)
        if (page.error.isNotBlank()) {
            Text(page.error, color = MaterialTheme.colorScheme.error)
            TextButton(enabled = !page.busy, onClick = page::retry) { Text(ui(R.string.retry)) }
        } else {
            LaunchedEffect(page, page.cursor, page.busy) { if (!page.busy) page.load(more = true) }
            TextButton(
                enabled = !page.busy,
                onClick = { page.load(more = true) },
                modifier = Modifier.testTag("inbox-more-${page.account.id.serverId}"),
            ) {
                if (page.loading)
                    CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                else Text(ui(R.string.inbox_load_older))
            }
        }
    }
}
