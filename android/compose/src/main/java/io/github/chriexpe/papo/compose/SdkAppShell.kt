@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.AndroidSdkClient
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.holdInteractiveWhileActive
import com.papo.sdk.serverListDeliveries
import kotlinx.coroutines.flow.onCompletion

/** Required real destinations; the launcher remains legacy until the entire graph is supplied. */
internal class SdkAppShellSlots(
    val lists: SdkChannelListSlots,
    val conversation:
        @Composable
        (
            SdkSessionOwner,
            SdkConversationTarget,
            FfiTimelineOpen?,
            () -> Unit,
            () -> Unit,
            (Boolean) -> Unit,
            SdkConversationRoute,
        ) -> Unit,
    val settings: @Composable (SdkSessionOwner, FfiSavedServer, () -> Unit, () -> Unit) -> Unit,
    val direct:
        @Composable
        (
            FfiClient,
            () -> Unit,
            (FfiSession, SdkConversationTarget, FfiTimelineOpen?) -> Unit,
            () -> Boolean,
        ) -> Unit,
    val inbox:
        @Composable
        (
            FfiClient,
            () -> Unit,
            (FfiSession, SdkConversationTarget, FfiTimelineOpen?) -> Unit,
        ) -> Unit,
    val demo: @Composable (() -> Unit, () -> Unit) -> Unit,
    val profile: (SdkSessionOwner, String, SdkConversationRoute) -> Unit,
    val options: (SdkSessionOwner, SdkConversationTarget, SdkConversationRoute) -> Unit,
)

/** Native original tabs and overlays over SDK registry/entry/session capabilities. */
@Composable
internal fun SdkAppShell(
    sdk: AndroidSdkClient,
    slots: SdkAppShellSlots,
    recoveryLink: String?,
    onRecoveryHandled: () -> Unit,
    directCount: Int?,
    notificationCount: Int?,
    notificationIntent: SdkNotificationIntent?,
    onNotificationHandled: () -> Unit,
) {
    val client = sdk.client
    val navigation =
        viewModel(key = "sdk-native-shell-${System.identityHashCode(client)}") {
            SdkShellNavigation(client)
        }
    val registry = navigation.registry
    val entry = navigation.entry
    val lifecycle = LocalLifecycleOwner.current
    var recovery by remember { mutableStateOf<String?>(null) }
    var demo by rememberSaveable { mutableStateOf(false) }
    var revealingChannels by remember { mutableStateOf(false) }
    val listStates = rememberSaveableStateHolder()
    DisposableEffect(navigation, lifecycle) {
        val interactive =
            client.holdInteractiveWhileActive(
                lifecycle,
                onFailure = { navigation.error = accountFailureMessage(it) },
            )
        val collection =
            client
                .serverListDeliveries()
                .onCompletion { cause ->
                    if (cause == null)
                        navigation.error = ui(R.string.sdk_registry_observation_ended)
                }
                .collectWhileActive(
                    lifecycle,
                    onFailure = { navigation.error = accountFailureMessage(it) },
                    apply = navigation::apply,
                )
        onDispose {
            collection.cancel()
            interactive.cancel()
        }
    }
    SdkConnectivity(client, registry.accounts.items) {
        navigation.error = accountFailureMessage(it)
    }
    LocalNetworkPermission(registry.servers.items.map { it.address }) { allowed ->
        if (allowed) sdkReconnectAccounts(client, registry.accounts.items)
        else navigation.error = ui(R.string.local_network_permission_error)
    }
    LaunchedEffect(recoveryLink) { if (recoveryLink != null) recovery = recoveryLink }
    LaunchedEffect(notificationIntent) {
        notificationIntent?.let {
            navigation.openNotification(it)
            onNotificationHandled()
        }
    }
    val original = navigation.owner
    LaunchedEffect(navigation.conversation) {
        if (navigation.conversation == null) revealingChannels = false
    }
    val lists = original?.let { owner ->
        key(owner) {
            rememberSdkChannelLists(
                owner,
                onFailure = {
                    if (owner.session.isClosed()) navigation.sessionEnded(owner)
                    else navigation.error = accountFailureMessage(it)
                },
                onEnded = { navigation.sessionEnded(owner) },
            )
        }
    }
    LaunchedEffect(
        original,
        navigation.pendingChannel,
        lists?.channels?.version,
        lists?.direct?.version,
    ) {
        navigation.pendingChannel?.let { id ->
            lists?.resolve(id)?.let(navigation::resolveRemembered)
        }
    }
    val showServers = {
        entry.abandon()
        navigation.selectTab("Servers")
    }
    BackHandler(
        entry.adding ||
            entry.setup != null ||
            demo ||
            navigation.conversation != null ||
            navigation.tab != "Chats"
    ) {
        when {
            entry.adding -> entry.dismiss()
            entry.setup != null -> entry.clearSetup()
            demo -> demo = false
            else -> navigation.back()
        }
    }
    SdkAccountPresentation(original) {
        if (demo) {
            slots.demo(
                { demo = false },
                {
                    demo = false
                    showServers()
                },
            )
            return@SdkAccountPresentation
        }
        val server = registry.servers.items.firstOrNull { it.id == navigation.selectedServer }
        val account = registry.accounts.items.firstOrNull { it.id == navigation.selectedAccount }
        val entryIntent = navigation.entryEpoch
        val chosen = navigation.conversation
        val conversationShown = original != null && lists != null && chosen != null
        var conversationWasPresent by remember(original, chosen?.id) { mutableStateOf(false) }
        LaunchedEffect(chosen?.id, lists?.channels?.version, lists?.direct?.version) {
            val id = chosen?.id ?: return@LaunchedEffect
            if (lists?.resolve(id) != null) conversationWasPresent = true
            else if (conversationWasPresent) navigation.closeConversation()
        }
        val openAddress: (String) -> Unit = { address ->
            entry.submit(
                address,
                registry,
                { navigation.selectServer(it) },
                navigation::addedServer,
            )
        }
        Box(Modifier.fillMaxSize()) {
            val pendingSetup = entry.setup
            when {
                conversationShown && !revealingChannels -> Unit
                !navigation.loaded || !navigation.placeLoaded ->
                    CircularProgressIndicator(Modifier.align(Alignment.Center))
                pendingSetup != null ->
                    SdkServerSetup(
                        pendingSetup.first,
                        pendingSetup.second,
                        onBack = { entry.clearSetup() },
                        onSwitch = { entry.show() },
                        onRecovery = { recovery = "" },
                    )
                registry.servers.items.isEmpty() &&
                    registry.removals.items.isEmpty() &&
                    navigation.tab != "Servers" ->
                    Welcome(
                        entry.opening,
                        entry.error.ifBlank { navigation.error },
                        clearError = {
                            entry.error = ""
                            navigation.error = ""
                        },
                        onDemo = { demo = true },
                        onRecovery = { recovery = "" },
                        onConnect = openAddress,
                    )
                navigation.tab == "Servers" ->
                    SdkServerList(
                        client,
                        registry,
                        navigation.selectedServer,
                        directCount,
                        notificationCount,
                        onAdd = { entry.show() },
                        onSelect = { navigation.selectServer(it) },
                        onDirect = { navigation.selectTab("GlobalDirect") },
                        onNotifications = { navigation.selectTab("GlobalNotifications") },
                        onDemo = { demo = true },
                        serverImage = slots.lists.serverImage,
                    )
                navigation.tab == "GlobalDirect" ->
                    listStates.SaveableStateProvider("global/direct") {
                        slots.direct(client, showServers, navigation::openTransferred) {
                            entryIntent == navigation.entryEpoch && navigation.tab == "GlobalDirect"
                        }
                    }
                navigation.tab == "GlobalNotifications" ->
                    listStates.SaveableStateProvider("global/notifications") {
                        slots.inbox(client, showServers, navigation::openTransferred)
                    }
                server == null -> CircularProgressIndicator(Modifier.align(Alignment.Center))
                original == null ->
                    key(server.id, account?.id, entryIntent) {
                        SdkAccountEntry(
                            client,
                            server,
                            account,
                            name =
                                entry.discovery?.takeIf { it.id == server.id }?.discovery?.name
                                    ?: server.address,
                            onBack = showServers,
                            onSwitch = { entry.show() },
                            onRecovery = { recovery = "" },
                            onSignedIn = { session -> navigation.signedIn(entryIntent, session) },
                        )
                    }
                lists != null ->
                    CompositionLocalProvider(
                        LocalSdkSessionOwner provides original,
                        LocalViewModelStoreOwner provides original,
                        LocalMediaOverlayBlocking provides
                            (LocalMediaOverlayBlocking.current || entry.adding || recovery != null),
                    ) {
                        if (navigation.tab == "Settings") {
                            slots.settings(original, server, navigation::back) {
                                navigation.logout(original)
                            }
                        } else {
                            listStates.SaveableStateProvider(
                                "${server.id}/${account?.id?.userId}/${navigation.tab}"
                            ) {
                                SdkConversationList(
                                    original,
                                    server,
                                    account,
                                    lists,
                                    direct = navigation.tab == "Direct",
                                    slots = slots.lists,
                                    onSettings = { navigation.selectTab("Settings") },
                                    onOpen = navigation::open,
                                    onProfile = {
                                        slots.profile(original, it, navigation.route(original))
                                    },
                                    onOptions = {
                                        slots.options(original, it, navigation.route(original))
                                    },
                                    onFailure = { navigation.error = accountFailureMessage(it) },
                                    route = navigation.route(original),
                                )
                            }
                        }
                    }
            }
            if (
                registry.servers.items.isNotEmpty() &&
                    (original != null ||
                        navigation.tab in
                            listOf("Servers", "GlobalDirect", "GlobalNotifications")) &&
                    navigation.tab != "Settings" &&
                    (navigation.conversation == null || revealingChannels) &&
                    entry.setup == null
            ) {
                FloatingNavigation(
                    if (navigation.tab == "GlobalDirect" || navigation.tab == "GlobalNotifications")
                        "Servers"
                    else navigation.tab,
                    { navigation.selectTab(it) },
                    Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(16.dp),
                )
            }
            if (original != null && lists != null && chosen != null)
                CompositionLocalProvider(
                    LocalSdkSessionOwner provides original,
                    LocalViewModelStoreOwner provides original,
                    LocalMediaOverlayBlocking provides
                        (LocalMediaOverlayBlocking.current || entry.adding || recovery != null),
                ) {
                    val opening = navigation.requestedOpen
                    slots.conversation(
                        original,
                        lists.resolve(chosen.id) ?: chosen,
                        opening,
                        { navigation.openingHandled(opening) },
                        navigation::closeConversation,
                        { revealingChannels = it },
                        navigation.route(original),
                    )
                }
            val feedback = navigation.error.ifBlank { if (entry.adding) "" else entry.error }
            if (
                feedback.isNotBlank() &&
                    (registry.servers.items.isNotEmpty() ||
                        !navigation.loaded ||
                        !navigation.placeLoaded)
            )
                FeedbackPill(
                    feedback,
                    {
                        navigation.error = ""
                        entry.error = ""
                    },
                    Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(12.dp),
                )
        }
        if (entry.adding)
            ModalBottomSheet(onDismissRequest = entry::dismiss) {
                AddServerForm(
                    entry.opening,
                    entry.error,
                    modifier = Modifier.padding(horizontal = 24.dp).navigationBarsPadding(),
                    onConnect = openAddress,
                )
                Spacer(Modifier.height(24.dp))
            }
        recovery?.let { link ->
            SdkAccountRecovery(link, server?.address.orEmpty()) {
                recovery = null
                onRecoveryHandled()
            }
        }
    }
}
