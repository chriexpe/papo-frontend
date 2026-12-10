@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.papo.sdk.connectionStates
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow

/** Original native list/header presentation, rendering the exact SDK channel and direct rows. */
@Composable
internal fun SdkConversationList(
    owner: SdkSessionOwner,
    server: FfiSavedServer,
    account: FfiSavedAccount?,
    lists: SdkChannelLists,
    direct: Boolean,
    slots: SdkChannelListSlots,
    onSettings: () -> Unit,
    onOpen: (SdkConversationTarget, FfiTimelineOpen?) -> Unit,
    onProfile: (String) -> Unit,
    onOptions: (SdkConversationTarget) -> Unit,
    onFailure: (Exception) -> Unit,
    route: SdkConversationRoute,
) {
    var metadata by remember(owner) { mutableStateOf<FfiServerMetadata?>(null) }
    var connection by remember(owner) { mutableStateOf<FfiConnectionStatus?>(null) }
    val capabilities = rememberSdkAccountCapabilities(owner, onFailure)
    var settings by remember(owner) { mutableStateOf<FfiNotificationSettings?>(null) }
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
        onFailure = {
            metadata = null
            onFailure(it)
        },
        apply = { metadata = it },
    )
    SdkSessionObservation(
        owner,
        remember(owner) { owner.session.connectionStates() },
        onFailure = {
            connection = null
            onFailure(it)
        },
        apply = { connection = it },
    )
    SdkSessionObservation(
        owner,
        remember(owner) {
            flow {
                val notifications = owner.session.notifications()
                try {
                    emitAll(
                        sdkObservation(
                            open = { notifications.observeSettings() },
                            next = { it.next() },
                            cancel = { it.cancel() },
                        )
                    )
                } finally {
                    notifications.release()
                    notifications.close()
                }
            }
        },
        onFailure = {
            settings = null
            onFailure(it)
        },
        apply = { settings = it },
    )
    val canAdmin =
        (capabilities?.server as? FfiServerCapabilitiesState.Available)?.value?.let {
            it.manageServer || it.manageChannels || it.manageRoles || it.manageWebhooks
        } == true
    val dimensions = LocalUiDimensions.current
    Column(Modifier.fillMaxSize().statusBarsPadding().imePadding()) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = dimensions.screenPadding, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(dimensions.contentGap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            SdkServerHeader(owner, server, metadata?.server, canAdmin, slots, Modifier.weight(1f))
            GlassPill(Modifier.size(dimensions.headerHeight), radius = 20) {
                Box(
                    Modifier.fillMaxSize()
                        .clickable(
                            onClickLabel = ui(R.string.client_settings),
                            onClick = onSettings,
                        )
                        .testTag("account-settings")
                        .semantics { contentDescription = ui(R.string.client_settings) }
                        .padding(4.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    slots.avatar(
                        owner,
                        owner.session.account().userId,
                        account?.displayName ?: account?.username.orEmpty(),
                        Modifier.fillMaxSize(),
                        RoundedCornerShape(16.dp),
                    )
                }
            }
        }
        connection?.state?.let { state ->
            if (state !is FfiConnectionState.Online)
                ConnectionBanner(
                    if (state is FfiConnectionState.Connecting) "connecting" else "offline"
                ) {
                    try {
                        owner.session.reconnect()
                    } catch (failure: Exception) {
                        onFailure(failure)
                    }
                }
        }
        slots.search(owner, lists, direct, onOpen, Modifier.weight(1f), route) {
            val members = if (direct) rememberSdkMembers(owner) else null
            val results =
                rememberLazyListState(
                    cacheWindow =
                        remember { LazyLayoutCacheWindow(aheadFraction = 2f, behindFraction = 2f) }
                )
            LazyColumn(
                Modifier.fillMaxSize()
                    .hazeSource(LocalHaze.current)
                    .testTag("conversation-results"),
                state = results,
                contentPadding = PaddingValues(start = 12.dp, end = 12.dp, bottom = 128.dp),
            ) {
                if (direct) {
                    item { SdkSearchHeading(ui(R.string.direct_messages)) }
                    if (lists.direct.rows.items.isEmpty())
                        item {
                            EmptyState(
                                ui(R.string.a_little_quiet_here),
                                ui(R.string.search_for_someone_to_start_a_direct_message),
                            )
                        }
                    items(lists.direct.rows.items, key = { it.channelId }) { item ->
                        val evidence = lists.badgeFor(item.channelId)
                        val target = SdkConversationTarget.Direct(item, evidence)
                        SdkDirectMessageItem(
                            owner,
                            item,
                            evidence,
                            slots,
                            nameColor =
                                sdkNameColor(
                                    members?.items?.firstOrNull { it.id == item.userId },
                                    MaterialTheme.colorScheme.onSurface,
                                ),
                            onOpen = { onOpen(target, null) },
                            onProfile = { onProfile(item.userId) },
                            onOptions = { onOptions(target) },
                        )
                    }
                } else {
                    if (lists.channels.rows.items.isEmpty())
                        item {
                            EmptyState(
                                ui(R.string.a_little_quiet_here),
                                ui(R.string.your_text_channels_will_appear_here),
                            )
                        }
                    items(lists.channels.rows.items, key = { it.id }) { channel ->
                        if (channel.kind == FfiChannelKind.CATEGORY)
                            SdkSearchHeading(channel.name.orEmpty().uppercase())
                        else {
                            val target = SdkConversationTarget.Channel(channel)
                            SdkChannelItem(
                                channel,
                                muted = settings?.mutes?.any { it.channelId == channel.id },
                                onOpen = { onOpen(target, null) },
                                onSettings = { onOptions(target) },
                            )
                        }
                    }
                }
            }
        }
    }
}
