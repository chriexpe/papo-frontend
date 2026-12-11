@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.DirectMessageState
import com.papo.sdk.collectWhileActive
import com.papo.sdk.directMessageDeliveries
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiDirectMessageItem
import com.papo.sdk.generated.displayName
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.launch

@Composable
internal fun GlobalAction(
    title: String,
    icon: ImageVector,
    count: Int,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    GlassPill(modifier, radius = 24) {
        Column(
            Modifier.fillMaxWidth()
                .heightIn(min = LocalUiDimensions.current.globalActionHeight)
                .clickable(onClick = onClick)
                .padding(LocalUiDimensions.current.rowPadding),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            BadgedBox(
                badge = {
                    if (count > 0) Badge { Text(if (count > 99) "99+" else count.toString()) }
                }
            ) {
                Icon(icon, null, Modifier.size(24.dp))
            }
            Text(
                title,
                style = MaterialTheme.typography.labelLarge,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** Shared by server-scoped and global lists; only the scope label changes. */
@Composable
internal fun DirectMessageItem(
    scope: AccountScope,
    dm: FfiDirectMessageItem,
    onOpen: () -> Unit,
    onProfile: () -> Unit,
    serverName: String? = null,
) {
    val name = displayName(dm.nickname, dm.username) ?: ui(R.string.someone)
    val badge = ConversationBadge.of(scope.badges(dm.channelId))
    DensityListItem(
        headlineContent = {
            Text(
                name,
                color = userNameColor(dm.userId),
                fontWeight = if (badge.unread) FontWeight.SemiBold else FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        },
        supportingContent =
            if (serverName != null)
                ({ Text(serverName, maxLines = 1, overflow = TextOverflow.Ellipsis) })
            else null,
        leadingContent = {
            Box(
                Modifier.size(48.dp).clickable(onClick = onProfile),
                contentAlignment = Alignment.Center,
            ) {
                CompositionLocalProvider(LocalAccountScope provides scope) {
                    UserAvatar(dm.userId, name, Modifier.size(LocalUiDimensions.current.listIcon))
                }
            }
        },
        trailingContent = {
            val label = badge.label
            if (label != null) Badge { Text(label) }
            else if (badge.unread)
                Box(Modifier.size(8.dp).background(MaterialTheme.colorScheme.primary, CircleShape))
            else Icon(Icons.Outlined.ChevronRight, null)
        },
        // Conversation options (hide, block) move with the people group.
        modifier =
            Modifier.testTag("dm-${dm.account.serverId}-${dm.account.userId}-${dm.channelId}")
                .clip(RoundedCornerShape(18.dp))
                .combinedClickable(
                    onClick = onOpen,
                    onLongClick = {},
                    onLongClickLabel = ui(R.string.conversation_options),
                ),
    )
}

@Composable
private fun GlobalHeader(title: String, onBack: () -> Unit, action: @Composable () -> Unit = {}) {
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
        Text(
            title,
            Modifier.weight(1f),
            style = MaterialTheme.typography.headlineSmall,
            fontWeight = FontWeight.SemiBold,
        )
        action()
    }
}

/**
 * Every signed-in account's direct conversations in one list, in the SDK's newest-activity order.
 * Each row keeps its own account; opening it uses that account, never the shown one.
 */
@Composable
internal fun GlobalDirectMessages(
    scopes: Map<FfiAccountId, AccountScope>,
    serverNames: Map<FfiAccountId, String>,
    onBack: () -> Unit,
    onProfile: (FfiAccountId, String) -> Unit,
    onOpen: (FfiAccountId, String) -> Unit,
) {
    var query by rememberSaveable { mutableStateOf("") }
    BackHandler(onBack = onBack)
    val owner = LocalLifecycleOwner.current
    val sessions = scopes.values.map { it.session }
    val state = remember(sessions) { DirectMessageState() }
    DisposableEffect(state, owner) {
        val collection =
            directMessageDeliveries(sessions).collectWhileActive(owner, onFailure = {}) {
                state.apply(it)
            }
        onDispose {
            collection.cancel()
            state.close()
        }
    }
    Column(Modifier.fillMaxSize().testTag("global-direct-messages")) {
        GlobalHeader(ui(R.string.direct_messages), onBack)
        OutlinedTextField(
            query,
            { query = it },
            Modifier.fillMaxWidth()
                .padding(horizontal = 20.dp, vertical = 8.dp)
                .testTag("direct-search"),
            placeholder = { Text(ui(R.string.search_names_or_servers)) },
            singleLine = true,
            shape = RoundedCornerShape(24.dp),
            leadingIcon = { Icon(Icons.Outlined.Search, null) },
            trailingIcon = {
                if (query.isNotBlank())
                    IconButton(onClick = { query = "" }) {
                        Icon(Icons.Outlined.Close, ui(R.string.clear_direct_search))
                    }
            },
        )
        val needle = query.trim()
        val rows =
            state.rows.items.filter { dm ->
                needle.isEmpty() ||
                    listOf(dm.nickname, dm.username, serverNames[dm.account]).any {
                        it.orEmpty().contains(needle, true)
                    }
            }
        LazyColumn(
            Modifier.weight(1f).hazeSource(LocalHaze.current).testTag("global-direct-list"),
            contentPadding = PaddingValues(12.dp, 8.dp, 12.dp, 140.dp),
        ) {
            if (rows.isEmpty())
                item {
                    EmptyState(
                        if (query.isBlank()) ui(R.string.no_direct_messages_yet)
                        else ui(R.string.no_matching_conversations),
                        if (query.isBlank()) ui(R.string.direct_messages_empty_description)
                        else ui(R.string.search_by_nickname_username_or_server_name),
                    )
                }
            items(
                rows,
                key = { "${it.account.serverId}/${it.account.userId}/${it.channelId}" },
            ) { dm ->
                val scope = scopes[dm.account] ?: return@items
                DirectMessageItem(
                    scope,
                    dm,
                    { onOpen(dm.account, dm.channelId) },
                    { onProfile(dm.account, dm.userId) },
                    serverName = serverNames[dm.account].orEmpty(),
                )
            }
        }
    }
}

/**
 * Every signed-in account's notifications in one list, newest first, in the established layout: the
 * SDK's inbox (the reliable list, apart from banners), older pages per account, Read per row and
 * for everything loaded. Opening a row uses its own account and the SDK's target.
 */
@Composable
internal fun GlobalNotifications(
    inboxes: AccountInboxes,
    scopes: Map<FfiAccountId, AccountScope>,
    serverNames: Map<FfiAccountId, String>,
    onBack: () -> Unit,
    onOpen: (FfiAccountId, String, String) -> Unit,
) {
    val coroutines = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    var loading by remember { mutableStateOf(true) }
    LaunchedEffect(inboxes) {
        loading = true
        inboxes.reload()
        loading = false
    }
    BackHandler(onBack = onBack)
    val rows = inboxes.entries
    val unread = rows.count { !inboxes.read(it) }
    fun failedRead() {
        coroutines.launch { snackbar.showSnackbar(ui(R.string.couldn_t_mark_notification_as_read)) }
    }
    Box(Modifier.fillMaxSize().testTag("global-notifications")) {
        Column(Modifier.fillMaxSize()) {
            GlobalHeader(ui(R.string.notifications), onBack) {
                IconButton(
                    onClick = {
                        coroutines.launch { if (!inboxes.markLoaded()) failedRead() }
                    },
                    enabled = unread > 0 && !inboxes.marking,
                    modifier =
                        Modifier.testTag("mark-loaded-notifications").semantics {
                            contentDescription = uiQuantity(R.plurals.inbox_mark_loaded, unread)
                        },
                ) {
                    if (inboxes.marking)
                        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                    else Icon(Icons.Outlined.DoneAll, null)
                }
            }
            if (loading || inboxes.accounts.values.any { it.loading })
                LinearProgressIndicator(Modifier.fillMaxWidth().padding(horizontal = 20.dp))
            LazyColumn(
                Modifier.weight(1f).hazeSource(LocalHaze.current).testTag("notification-list"),
                contentPadding = PaddingValues(12.dp, 8.dp, 12.dp, 140.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (rows.isEmpty() && !loading && inboxes.accounts.values.none { it.failed })
                    item {
                        EmptyState(
                            ui(R.string.all_quiet_for_now),
                            ui(R.string.notifications_from_your_signed_in_servers_will_appear_here),
                        )
                    }
                items(rows, key = { it.key }) { entry ->
                    val scope = scopes[entry.view.account]
                    CompositionLocalProvider(LocalAccountScope provides scope) {
                        NotificationInboxRow(
                            entry,
                            scope,
                            serverNames[entry.view.account].orEmpty(),
                            read = inboxes.read(entry),
                            reading = inboxes.marking,
                            onRead = {
                                coroutines.launch {
                                    if (!inboxes.markRead(listOf(entry))) failedRead()
                                }
                            },
                            onOpen = { channel, message ->
                                onOpen(entry.view.account, channel, message)
                            },
                        )
                    }
                }
                items(
                    inboxes.accounts.entries
                        .filter { it.value.next != null || it.value.failed }
                        .map { it.key to it.value },
                    key = { "page/${it.first.serverId}/${it.first.userId}" },
                ) { (account, inbox) ->
                    Column(
                        Modifier.fillMaxWidth().padding(12.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            serverNames[account].orEmpty(),
                            style = MaterialTheme.typography.labelLarge,
                        )
                        if (inbox.failed)
                            TextButton(
                                enabled = !inbox.loading,
                                onClick = {
                                    coroutines.launch {
                                        if (inbox.next != null) inboxes.more(account)
                                        else inboxes.reload()
                                    }
                                },
                            ) {
                                Text(ui(R.string.retry))
                            }
                        else {
                            // Older pages come as the list's end shows, as before.
                            LaunchedEffect(account, inbox.next, inbox.loading) {
                                if (!inbox.loading) inboxes.more(account)
                            }
                            TextButton(
                                enabled = !inbox.loading,
                                onClick = { coroutines.launch { inboxes.more(account) } },
                            ) {
                                if (inbox.loading)
                                    CircularProgressIndicator(
                                        Modifier.size(18.dp),
                                        strokeWidth = 2.dp,
                                    )
                                else Text(ui(R.string.inbox_load_older))
                            }
                        }
                    }
                }
            }
        }
        SnackbarHost(
            snackbar,
            Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(12.dp),
        )
    }
}
