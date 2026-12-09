@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.AndroidSdkClient
import com.papo.sdk.ServerListState
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.serverListDeliveries
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.onCompletion
import kotlinx.coroutines.launch

/**
 * Native account navigation over the supplied application client. Feature slots receive exact SDK
 * sessions; this shell never constructs a client, opens legacy accounts, or mirrors chat state.
 */
@Composable
internal fun SdkAccountsShell(
    owner: AndroidSdkClient,
    directCount: Int,
    notificationCount: Int,
    recoveryLink: String?,
    onRecoveryHandled: () -> Unit,
    onDemo: () -> Unit,
    serverImage: @Composable (FfiSession?, FfiAdmittedServer?, String, Modifier) -> Unit,
    accountContent:
        @Composable
        (FfiSession, ConversationNavigation?, () -> Unit, () -> Unit) -> Unit,
    directContent:
        @Composable
        (FfiClient, () -> Unit, (FfiSession, String, FfiTimelineOpen?) -> Unit) -> Unit,
    notificationContent:
        @Composable
        (FfiClient, () -> Unit, (FfiSession, String, FfiTimelineOpen?) -> Unit) -> Unit,
) {
    val client = owner.client
    val registry = remember(client) { ServerListState() }
    var loaded by remember(client) { mutableStateOf(false) }
    var placeLoaded by remember(client) { mutableStateOf(false) }
    var selecting by remember(client) { mutableStateOf(false) }
    var registryFailure by remember(client) { mutableStateOf("") }
    var selectedServer by rememberSaveable { mutableStateOf<String?>(null) }
    var selectedUser by rememberSaveable { mutableStateOf<String?>(null) }
    var destination by rememberSaveable { mutableStateOf(AccountDestination.ACCOUNT) }
    var adding by remember { mutableStateOf(false) }
    var addressRequest by remember { mutableStateOf<ServerAddressSubmission?>(null) }
    val opening = addressRequest != null
    var error by remember { mutableStateOf("") }
    var discovery by remember(client) { mutableStateOf<FfiAddedServer?>(null) }
    var setup by remember(client) { mutableStateOf<Pair<String, FfiServerSetup>?>(null) }
    var recovery by remember { mutableStateOf<String?>(null) }
    var routedSession by remember(client) { mutableStateOf<FfiSession?>(null) }
    var navigation by remember(client) { mutableStateOf<ConversationNavigation?>(null) }
    val scope = rememberCoroutineScope()
    val lifecycle = LocalLifecycleOwner.current
    DisposableEffect(client, lifecycle) {
        val collection =
            client
                .serverListDeliveries()
                .onCompletion { cause ->
                    if (cause == null) registryFailure = ui(R.string.sdk_registry_observation_ended)
                }
                .collectWhileActive(
                    lifecycle,
                    onFailure = { registryFailure = accountFailureMessage(it) },
                    apply = {
                        registry.apply(it)
                        loaded = true
                    },
                )
        onDispose { collection.cancel() }
    }
    DisposableEffect(registry) { onDispose { registry.close() } }
    DisposableEffect(routedSession) {
        val original = routedSession
        onDispose { original?.close() }
    }
    DisposableEffect(setup?.second) {
        val original = setup?.second
        onDispose {
            original?.release()
            original?.close()
        }
    }
    LaunchedEffect(recoveryLink) {
        if (recoveryLink != null) recovery = recoveryLink
    }
    LaunchedEffect(client, loaded) {
        if (!loaded || placeLoaded) return@LaunchedEffect
        try {
            val remembered = client.rememberedPlace()
            if (selectedServer == null)
                when (val place = remembered.place) {
                    is FfiLastPlace.Server -> {
                        selectedServer = place.serverId
                        selectedUser =
                            shownAccount(registry.accounts.items, place.serverId)?.id?.userId
                    }
                    is FfiLastPlace.Direct -> destination = AccountDestination.DIRECT
                    else -> Unit
                }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            error = accountFailureMessage(failure)
        } finally {
            placeLoaded = true
        }
    }
    LaunchedEffect(registry.version, placeLoaded) {
        if (placeLoaded && selectedServer == null && destination != AccountDestination.DIRECT) {
            registry.servers.items.firstOrNull()?.let { first ->
                selectedServer = first.id
                selectedUser = shownAccount(registry.accounts.items, first.id)?.id?.userId
            }
        }
    }
    suspend fun select(place: FfiLastPlace, account: FfiSavedAccount?) {
        if (selecting) return
        selecting = true
        error = ""
        var source: FfiSession? = null
        try {
            source = account?.let {
                try {
                    client.session(it.id)
                } catch (_: FfiException.Unverified) {
                    null
                }
            }
            source?.makeActive()
            client.rememberPlace(place)
            navigation = null
            routedSession = source
            source = null
            when (place) {
                is FfiLastPlace.Server -> {
                    selectedServer = place.serverId
                    selectedUser = account?.id?.userId
                    destination = AccountDestination.ACCOUNT
                }
                is FfiLastPlace.Direct -> destination = AccountDestination.DIRECT
                FfiLastPlace.Unsupported -> Unit
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            error = accountFailureMessage(failure)
        } finally {
            source?.close()
            selecting = false
        }
    }
    // The caller transfers an independently owned wrapper after its SDK navigation writes.
    val openConversation: (FfiSession, String, FfiTimelineOpen?) -> Unit =
        { original, channelId, target ->
            if (original.isClosed()) {
                original.close()
                error = ui(R.string.account_changed)
            } else {
                val account = original.account()
                selectedServer = account.serverId
                selectedUser = account.userId
                routedSession = original
                navigation = ConversationNavigation(original, channelId, target)
                destination = AccountDestination.ACCOUNT
            }
        }
    LaunchedEffect(addressRequest) {
        val submission = addressRequest ?: return@LaunchedEffect
        val address = submission.address
        error = ""
        try {
            val id = canonicalServerAddress(address).id
            val saved = registry.servers.items.firstOrNull { it.id == id }
            if (saved != null) {
                select(FfiLastPlace.Server(saved.id), shownAccount(registry.accounts.items, id))
            } else {
                val added = client.addServer(address, unixMicrosNow())
                client.rememberPlace(FfiLastPlace.Server(added.id))
                discovery = added
                navigation = null
                routedSession = null
                selectedServer = added.id
                selectedUser = null
                destination = AccountDestination.ACCOUNT
            }
            adding = false
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: FfiDiscoveryException.Failed) {
            if (failure.classification == FfiDiscoveryFailure.NOT_SET_UP) {
                try {
                    setup = address to client.prepareServerSetup(address)
                    adding = false
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (setupFailure: Exception) {
                    error = accountFailureMessage(setupFailure)
                }
            } else error = accountFailureMessage(failure)
        } catch (failure: Exception) {
            error = accountFailureMessage(failure)
        } finally {
            if (addressRequest === submission) addressRequest = null
        }
    }
    val servers = {
        navigation = null
        routedSession = null
        destination = AccountDestination.SERVERS
    }
    BackHandler(adding || setup != null || destination != AccountDestination.ACCOUNT) {
        when {
            adding -> {
                addressRequest = null
                adding = false
            }
            setup != null -> setup = null
            destination == AccountDestination.DIRECT ||
                destination == AccountDestination.NOTIFICATIONS -> servers()
            else -> destination = AccountDestination.ACCOUNT
        }
    }
    Box(Modifier.fillMaxSize()) {
        val pendingSetup = setup
        val server = registry.servers.items.firstOrNull { it.id == selectedServer }
        when {
            registryFailure.isNotBlank() ->
                Text(
                    registryFailure,
                    Modifier.fillMaxWidth().systemBarsPadding().padding(24.dp),
                    color = MaterialTheme.colorScheme.error,
                )
            !loaded || !placeLoaded -> CircularProgressIndicator(Modifier.align(Alignment.Center))
            pendingSetup != null ->
                SdkServerSetup(
                    client,
                    pendingSetup.first,
                    pendingSetup.second,
                    onBack = { setup = null },
                    onConfigured = {
                        discovery = it
                        navigation = null
                        routedSession = null
                        selectedServer = it.id
                        selectedUser = null
                        destination = AccountDestination.ACCOUNT
                        setup = null
                    },
                )
            registry.servers.items.isEmpty() && registry.removals.items.isEmpty() ->
                Welcome(
                    opening = opening,
                    error = error,
                    clearError = { error = "" },
                    onDemo = onDemo,
                    onRecovery = { recovery = "" },
                    notice = ui(R.string.sdk_fresh_profile),
                    onConnect = { addressRequest = ServerAddressSubmission(it) },
                )
            destination == AccountDestination.DIRECT ->
                directContent(client, servers, openConversation)
            destination == AccountDestination.NOTIFICATIONS ->
                notificationContent(client, servers, openConversation)
            destination == AccountDestination.SERVERS ||
                server == null ||
                (selectedUser != null &&
                    registry.accounts.items.none {
                        it.id.serverId == selectedServer && it.id.userId == selectedUser
                    }) ->
                SdkServerList(
                    client,
                    registry,
                    selectedServer,
                    directCount,
                    notificationCount,
                    onAdd = { adding = true },
                    onSelect = { chosen, account ->
                        scope.launch { select(FfiLastPlace.Server(chosen.id), account) }
                    },
                    onDirect = { scope.launch { select(FfiLastPlace.Direct(null), null) } },
                    onNotifications = { destination = AccountDestination.NOTIFICATIONS },
                    onDemo = onDemo,
                    serverImage = serverImage,
                )
            else -> {
                val account =
                    if (selectedUser == null) {
                        shownAccount(registry.accounts.items, server.id)
                    } else
                        registry.accounts.items.firstOrNull {
                            it.id.serverId == server.id && it.id.userId == selectedUser
                        }
                key(client, server.id, account?.id, routedSession) {
                    SdkAccountEntry(
                        client,
                        server,
                        account,
                        name =
                            discovery?.takeIf { it.id == server.id }?.discovery?.name
                                ?: server.address,
                        onBack = servers,
                        onSwitch = { adding = true },
                        onRecovery = { recovery = "" },
                        onSignedIn = { signedIn, warning ->
                            if (signedIn.isClosed()) {
                                signedIn.close()
                                error = ui(R.string.account_changed)
                            } else {
                                val identity = signedIn.account()
                                selectedServer = identity.serverId
                                selectedUser = identity.userId
                                navigation = null
                                routedSession = signedIn
                                error = warning.orEmpty()
                            }
                        },
                        originalSession = routedSession,
                    ) { session ->
                        val request = navigation
                        if (routedSession != null && session.account() != account?.id) {
                            AccountEntryUnavailable(ui(R.string.account_changed), servers)
                        } else {
                            CompositionLocalProvider(
                                LocalMediaOverlayBlocking provides
                                    (LocalMediaOverlayBlocking.current ||
                                        adding ||
                                        recovery != null)
                            ) {
                                accountContent(
                                    session,
                                    request,
                                    {
                                        if (navigation === request) navigation = null
                                    },
                                    servers,
                                )
                            }
                        }
                    }
                }
            }
        }
        if (selecting) LinearProgressIndicator(Modifier.fillMaxWidth().align(Alignment.TopCenter))
        if (error.isNotBlank() && !adding && registry.servers.items.isNotEmpty()) {
            FeedbackPill(
                error,
                { error = "" },
                Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(12.dp),
            )
        }
    }
    if (adding)
        ModalBottomSheet(
            onDismissRequest = {
                addressRequest = null
                adding = false
            }
        ) {
            AddServerForm(
                opening,
                error,
                modifier = Modifier.padding(horizontal = 24.dp).navigationBarsPadding(),
                onConnect = { addressRequest = ServerAddressSubmission(it) },
            )
            Spacer(Modifier.height(24.dp))
        }
    recovery?.let { link ->
        SdkAccountRecovery(
            client,
            registry,
            link,
            registry.servers.items.firstOrNull { it.id == selectedServer }?.address.orEmpty(),
        ) {
            recovery = null
            onRecoveryHandled()
        }
    }
}
