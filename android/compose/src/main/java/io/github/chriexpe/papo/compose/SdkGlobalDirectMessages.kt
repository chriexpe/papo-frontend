package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.badgeSnapshots
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation
import com.papo.sdk.serverListDeliveries
import dev.chrisbanes.haze.hazeSource

private data class SdkDirectDisplay(
    val source: SdkDirectSource,
    val name: String,
    val members: List<FfiMemberItem>,
    val badges: FfiSessionBadgeSnapshot?,
)

/**
 * Original global list and controls, retaining shared activity order and original account sources.
 */
@Composable
internal fun SdkGlobalDirectMessages(
    client: FfiClient,
    onBack: () -> Unit,
    onOpen: (FfiSession, SdkConversationTarget, FfiTimelineOpen?) -> Unit,
    isCurrent: () -> Boolean,
    onProfile: (SdkSessionOwner, String, SdkConversationRoute) -> Unit,
    onOptions: (SdkSessionOwner, SdkConversationTarget, SdkConversationRoute) -> Unit,
) {
    val state =
        viewModel(key = "sdk-global-direct-${System.identityHashCode(client)}") {
            SdkGlobalDirectState(client)
        }
    val lifecycle = LocalLifecycleOwner.current
    var query by rememberSaveable { mutableStateOf("") }
    DisposableEffect(state, lifecycle) {
        val token = state.mount()
        val registry =
            client.serverListDeliveries().collectWhileActive(
                lifecycle,
                onFailure = {
                    if (state.isMounted(token))
                        state.error = ui(R.string.sdk_global_direct_unavailable)
                },
            ) {
                if (state.isMounted(token)) {
                    state.registry.apply(it)
                    state.loaded = true
                    state.synchronize()
                }
            }
        val sessions =
            sdkObservation(
                    open = { client.observeSessionChanges() },
                    next = { if (it.next()) Unit else null },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(
                    lifecycle,
                    onFailure = {
                        if (state.isMounted(token))
                            state.error = ui(R.string.sdk_global_direct_unavailable)
                    },
                ) {
                    if (state.isMounted(token)) state.synchronize()
                }
        state.synchronize()
        onDispose {
            registry.cancel()
            sessions.cancel()
            state.stopObserving(token)
        }
    }
    val sources =
        state.sources
            .map { source -> key(source) { rememberSdkDirectDisplay(source) } }
            .associateBy { it.source.owner.account }
    BackHandler(onBack = onBack)
    Column(Modifier.fillMaxSize().testTag("global-direct-messages")) {
        GlobalHeader(ui(R.string.direct_messages), onBack)
        SdkGlobalDirectSearch(query) { query = it }
        if (!state.loaded || (!state.available && state.error.isBlank()))
            LinearProgressIndicator(Modifier.fillMaxWidth().padding(horizontal = 20.dp))
        LazyColumn(
            Modifier.weight(1f).hazeSource(LocalHaze.current).testTag("global-direct-list"),
            contentPadding = PaddingValues(12.dp, 8.dp, 12.dp, 140.dp),
        ) {
            if (query.isNotBlank())
                item {
                    Text(
                        ui(R.string.sdk_global_direct_search_gap),
                        Modifier.padding(20.dp),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            else {
                if (state.error.isNotBlank())
                    item {
                        Column(Modifier.fillMaxWidth().padding(20.dp)) {
                            Text(state.error, color = MaterialTheme.colorScheme.error)
                            TextButton(onClick = state::synchronize) { Text(ui(R.string.retry)) }
                        }
                    }
                if (
                    state.loaded &&
                        state.available &&
                        state.direct.rows.items.isEmpty() &&
                        state.unavailable.isEmpty() &&
                        state.error.isBlank()
                )
                    item {
                        EmptyState(
                            ui(R.string.no_direct_messages_yet),
                            ui(R.string.direct_messages_empty_description),
                        )
                    }
                items(state.direct.rows.items, key = { "${it.account}/${it.channelId}" }) { item ->
                    sources[item.account]?.let { display ->
                        val owner = display.source.owner
                        val badges =
                            display.badges
                                ?.takeIf { it.available }
                                ?.channels
                                ?.firstOrNull { it.channelId == item.channelId }
                                ?.badges
                        val target = SdkConversationTarget.Direct(item, badges)
                        val route = state.route(owner, isCurrent, onOpen)
                        CompositionLocalProvider(
                            LocalSdkSessionOwner provides owner,
                            LocalViewModelStoreOwner provides owner,
                        ) {
                            SdkDirectRow(
                                item,
                                badges,
                                sdkNameColor(
                                    display.members.firstOrNull { it.id == item.userId },
                                    MaterialTheme.colorScheme.onSurface,
                                ),
                                avatar = { SdkUserAvatar(owner, item.userId, target.title, it) },
                                onOpen = { route.open(target) },
                                onProfile = {
                                    if (route.isCurrent()) onProfile(owner, item.userId, route)
                                },
                                onOptions = {
                                    if (route.isCurrent()) onOptions(owner, target, route)
                                },
                                server = display.name,
                            )
                        }
                    }
                }
                items(state.unavailable, key = { "unavailable/${it.id}" }) { account ->
                    Column(Modifier.fillMaxWidth().padding(20.dp)) {
                        Text(
                            state.registry.servers.items
                                .firstOrNull { it.id == account.id.serverId }
                                ?.address
                                .orEmpty(),
                            style = MaterialTheme.typography.labelLarge,
                        )
                        Text(
                            ui(R.string.sdk_global_direct_account_unavailable),
                            color = MaterialTheme.colorScheme.error,
                        )
                        TextButton(onClick = state::synchronize) { Text(ui(R.string.retry)) }
                    }
                }
            }
        }
    }
}

@Composable
internal fun SdkGlobalDirectSearch(query: String, onChange: (String) -> Unit) {
    OutlinedTextField(
        query,
        onChange,
        Modifier.fillMaxWidth()
            .padding(horizontal = 20.dp, vertical = 8.dp)
            .testTag("direct-search"),
        placeholder = { Text(ui(R.string.search_names_or_servers)) },
        singleLine = true,
        shape = RoundedCornerShape(24.dp),
        leadingIcon = { Icon(Icons.Outlined.Search, null) },
        trailingIcon = {
            if (query.isNotBlank())
                IconButton(onClick = { onChange("") }) {
                    Icon(Icons.Outlined.Close, ui(R.string.clear_direct_search))
                }
        },
    )
}

@Composable
private fun rememberSdkDirectDisplay(source: SdkDirectSource): SdkDirectDisplay {
    val owner = source.owner
    val metadata = rememberSdkServerMetadata(owner)
    val members = rememberSdkMembers(owner)
    var badges by remember(owner) { mutableStateOf<FfiSessionBadgeSnapshot?>(null) }
    SdkSessionObservation(
        owner,
        remember(owner) { owner.session.badgeSnapshots() },
        onFailure = { badges = null },
        apply = { badges = it },
    )
    return SdkDirectDisplay(
        source,
        metadata?.server?.name ?: source.server.address,
        members.items,
        badges,
    )
}
