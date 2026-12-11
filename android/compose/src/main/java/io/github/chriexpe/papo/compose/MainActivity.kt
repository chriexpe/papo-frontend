@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import android.app.Activity
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.*
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiAuth
import com.papo.sdk.generated.FfiAuthState
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.FfiOperationValue
import com.papo.sdk.holdInteractiveWhileActive
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.hazeSource
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private val application: PapoApplication
        get() = getApplication() as PapoApplication

    override fun attachBaseContext(base: android.content.Context) {
        super.attachBaseContext(AppLanguage.context(base))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        AppLanguage.update(this)
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        consumeRecovery(intent)
        consumeNotified(intent)
        holdInteractive()
        setContent { PapoApp() }
    }

    override fun onStart() {
        super.onStart()
        // Returning to the app is a reconnect hint, as on desktop after a resume.
        application.sdk.reconnectAll()
        application.updates.check()
    }

    override fun onNewIntent(intent: android.content.Intent) {
        super.onNewIntent(intent)
        consumeRecovery(intent)
        consumeNotified(intent)
    }

    /**
     * While the app is visible it owns the accounts' connections: the SDK's interactive guard keeps
     * background runs out of the way, released whenever the app leaves the screen.
     */
    private fun holdInteractive() {
        lifecycleScope.launch {
            val ready = application.sdk.opening.first { it is SdkOpening.Ready } as SdkOpening.Ready
            ready.client.holdInteractiveWhileActive(this@MainActivity) {
                android.util.Log.i("Papo", "interactive guard ended: ${it::class.simpleName}")
            }
        }
    }

    private fun consumeNotified(intent: android.content.Intent?) {
        val message = NotifiedMessage.of(intent) ?: return
        application.offerNotified(message)
        // Handled once: a recreated activity must not open it again.
        intent?.replaceExtras(null as Bundle?)
    }

    private fun consumeRecovery(intent: android.content.Intent?) {
        val raw = intent?.dataString ?: return
        if (isRecoveryIntent(raw)) {
            application.offerRecovery(raw)
            intent.data = null
        }
    }
}

@Composable
fun PapoApp() {
    val context = LocalContext.current
    val application = context.applicationContext as PapoApplication
    val updates = application.updates
    val localeConfiguration = androidx.compose.ui.platform.LocalConfiguration.current
    LaunchedEffect(localeConfiguration) { AppLanguage.update(context) }
    val preferences = LocalContext.current.getSharedPreferences("compose-appearance", 0)
    val appearance = remember(preferences) { ClientPreferences(preferences) }
    DisposableEffect(appearance) { onDispose { appearance.close() } }
    val theme = appearance.theme
    val glass = appearance.glass
    // Text size and spacing are this device's, the same for every account (as on desktop).
    val messageAppearance = appearance.messageAppearance
    val dark =
        when (theme) {
            "Dark" -> true
            "Light" -> false
            else -> isSystemInDarkTheme()
        }
    val view = LocalView.current
    SideEffect {
        (view.context as? Activity)?.window?.let { window ->
            WindowCompat.getInsetsController(window, view).apply {
                isAppearanceLightStatusBars = !dark
                isAppearanceLightNavigationBars = !dark
            }
        }
    }
    val colors =
        if (dark)
            darkColorScheme(
                primary = Color(0xFF6BB1FF),
                onPrimary = Color(0xFF001D36),
                primaryContainer = Color(0xFF123A62),
                secondaryContainer = Color(0xFF123A62),
                onSecondaryContainer = Color(0xFFBEDDFF),
                background = Color(0xFF161618),
                surface = Color(0xFF1F1F22),
                surfaceContainer = Color(0xFF29292E),
                surfaceContainerLow = Color(0xFF1F1F22),
                surfaceContainerHigh = Color(0xFF2C2C30),
                surfaceContainerHighest = Color(0xFF323236),
                outline = Color(0xFF85858F),
                outlineVariant = Color(0xFF3C3C44),
                onBackground = Color(0xFFF4F4F7),
                onSurface = Color(0xFFF4F4F7),
                onSurfaceVariant = Color(0xFFB9BBC4),
            )
        else
            lightColorScheme(
                primary = Color(0xFF0060C5),
                primaryContainer = Color(0xFFD9E9FF),
                secondaryContainer = Color(0xFFD9E9FF),
                onSecondaryContainer = Color(0xFF00325A),
                background = Color(0xFFF9FAFC),
                surface = Color(0xFFF4F4F7),
                surfaceContainer = Color(0xFFECEEF3),
                surfaceContainerLow = Color(0xFFF4F4F7),
                surfaceContainerHigh = Color(0xFFE6E8ED),
                surfaceContainerHighest = Color(0xFFDEE1E7),
                outline = Color(0xFF777C85),
                outlineVariant = Color(0xFFD9DCE3),
                onBackground = Color(0xFF191B21),
                onSurface = Color(0xFF191B21),
                onSurfaceVariant = Color(0xFF555D69),
            )
    MaterialTheme(
        colorScheme = colors,
        typography = remember(messageAppearance.font) { messageTypography(messageAppearance.font) },
    ) {
        val haze = remember { HazeState() }
        CompositionLocalProvider(
            LocalHaze provides haze,
            LocalAppUpdates provides updates,
            LocalClientPreferences provides appearance,
            LocalUiDimensions provides UiDimensions(appearance.uiDensity),
            LocalMessageAppearance provides messageAppearance,
            LocalGlass provides glass,
            LocalContentColor provides colors.onSurface,
        ) {
            ExternalLinkHost(application::offerRecovery) {
                val opening by application.sdk.opening.collectAsStateWithLifecycle()
                Box(Modifier.fillMaxSize().background(colors.background)) {
                    when (val profile = opening) {
                        is SdkOpening.Ready -> PapoShell(profile.client, application)
                        else -> {
                            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                CircularProgressIndicator()
                            }
                            if (profile is SdkOpening.Failed)
                                FeedbackPill(
                                    ui(R.string.could_not_open_server),
                                    application.sdk::retry,
                                    Modifier.align(Alignment.TopCenter)
                                        .statusBarsPadding()
                                        .padding(12.dp),
                                )
                        }
                    }
                }
                UpdateSheet(updates)
            }
        }
    }
}

/**
 * The established navigation shell over the SDK registry: Welcome until a server is saved, the
 * sign-in screen while the shown account cannot show its chats, otherwise the tabs.
 */
@Composable
private fun PapoShell(client: FfiClient, application: PapoApplication) {
    val coroutines = rememberCoroutineScope()
    var feedback by remember { mutableStateOf("") }
    val registry = rememberServerList(client) { feedback = ui(R.string.could_not_open_server) }
    val entry = remember(client) { AccountEntry(client, coroutines) }
    RestoreSelection(entry)
    val servers = registry.list.shownServers()
    val shown =
        servers.firstOrNull { it.server.id == entry.selectedServerId } ?: servers.firstOrNull()
    LocalNetworkPermission(
        servers.map { it.server.address },
        onAllowed = application.sdk::reconnectAll,
        onDenied = { feedback = ui(R.string.local_network_permission_error) },
    )
    val localNetwork =
        rememberLocalNetworkRequest(
            onDenied = { entry.error = ui(R.string.local_network_permission_error) }
        )
    fun addServer(address: String, onAdded: () -> Unit = {}) =
        localNetwork(withDefaultScheme(address)) {
            entry.addServer(address, registry.list.servers.items, onAdded)
        }
    // A link offered before the profile opened waits in the application until now.
    val recoveryLink by application.recoveryLink.collectAsStateWithLifecycle()
    recoveryLink?.let { link ->
        AccountRecovery(link, shown?.server?.address.orEmpty(), application::consumeRecovery) {
            server,
            raw,
            password ->
            entry.resetPassword(server, raw, password, registry.list.servers.items)
        }
    }
    var adding by rememberSaveable { mutableStateOf(false) }
    var tab by rememberSaveable { mutableStateOf("Chats") }
    var settingsOrigin by rememberSaveable { mutableStateOf("Chats") }
    val setup = entry.setup
    var authRenewal by remember { mutableIntStateOf(0) }
    val auth = shown?.let { rememberAuth(client, it, authRenewal) }
    val authState = auth?.stateWithLifecycle()?.value
    val signedIn = authState?.showsChat == true
    val scopes = rememberAccountScopes(client, servers.mapNotNull { it.account?.id })
    val scope = shown?.account?.let { scopes[it.id] }
    val conversationStates = rememberSaveableStateHolder()
    // The open conversation belongs to the account it was opened from, never a later one.
    var conversationServer by rememberSaveable { mutableStateOf("") }
    var conversationUser by rememberSaveable { mutableStateOf("") }
    var conversationId by rememberSaveable { mutableStateOf("") }
    // A message to open the conversation at (a search hit); empty opens it as usual.
    var conversationFocus by rememberSaveable { mutableStateOf("") }
    val showingConversation =
        conversationId.isNotEmpty() &&
            scope != null &&
            scope.account.serverId == conversationServer &&
            scope.account.userId == conversationUser
    /**
     * Sign out as desktop does: the server ends the session (`logout`), then the SDK forgets the
     * account. Like desktop, a failure of either is not shown; the SDK's account list says what
     * remains.
     */
    fun signOut(account: FfiAccountId) {
        tab = "Servers"
        conversationId = ""
        coroutines.launch {
            runCatching { client.accountAuth(account).logout() }
            runCatching { client.removeAccount(account) }
        }
    }

    fun enterConversation(account: FfiAccountId, channelId: String, focus: String = "") {
        if (shown?.account?.id != account) entry.select(account.serverId)
        conversationFocus = focus
        conversationServer = account.serverId
        conversationUser = account.userId
        conversationId = channelId
        tab = if (tab == "Direct" || tab == "GlobalDirect") "Direct" else "Chats"
    }
    val leaveConversation: () -> Unit = { conversationId = "" }
    // Each signed-in account's server name, for rows that mix accounts: the server's own name
    // once its account is open here, else its address.
    val serverNames =
        servers
            .mapNotNull { shown ->
                val account = shown.account?.id ?: return@mapNotNull null
                account to
                    (scopes[account]?.metadata?.server?.name ?: addressLabel(shown.server.address))
            }
            .toMap()
    // The notification inbox of every account; the Servers tab shows its unread count.
    val inboxes = remember(client) { AccountInboxes(client) }
    LaunchedEffect(inboxes, tab == "Servers", scopes.keys) {
        if (tab == "Servers") inboxes.reload()
    }
    // A tapped notification opens its message once the saved accounts are known; an account no
    // longer signed in here opens nothing.
    val notified by application.notified.collectAsStateWithLifecycle()
    LaunchedEffect(notified, registry.loaded) {
        val message = notified ?: return@LaunchedEffect
        if (!registry.loaded) return@LaunchedEffect
        application.consumeNotified()
        if (servers.any { it.account?.id == message.account })
            enterConversation(message.account, message.channelId, message.messageId)
    }
    // A person's or an app author's card, over whatever is shown.
    var profileOf by remember { mutableStateOf<Pair<FfiAccountId, String>?>(null) }
    var externalAuthor by remember { mutableStateOf<MessageItem?>(null) }
    // The list stays below an open conversation, composed only while the swipe reveals it.
    var revealingChannels by remember { mutableStateOf(false) }
    LaunchedEffect(showingConversation) { if (!showingConversation) revealingChannels = false }

    // Child dialogs, sheets and the IME consume Back first. Keep the activity alive until
    // navigation reaches the conversation list.
    BackHandler(showingConversation || tab != "Chats" || adding) {
        when {
            adding -> adding = false
            showingConversation -> leaveConversation()
            tab == "GlobalDirect" || tab == "GlobalNotifications" -> tab = "Servers"
            tab == "Settings" -> tab = settingsOrigin
            else -> tab = "Chats"
        }
    }
    Box(Modifier.fillMaxSize()) {
        if (!registry.loaded) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                CircularProgressIndicator()
            }
        } else if (setup != null) {
            Authentication(
                name = addressLabel(setup.address),
                address = setup.address,
                step = if (setup.owner == null) AuthStep.Credentials else AuthStep.NameServer,
                busy = entry.opening,
                error = entry.error,
                onBack = {
                    entry.abandonSetup()
                    tab = "Servers"
                },
                onSwitch = { adding = true },
                onRecovery = { application.offerRecovery("") },
                onUnlock = {},
                onCreateServer = entry::createServer,
                onSignIn = entry::setupOwner,
            )
        } else if (servers.isEmpty()) {
            Welcome(
                entry.opening,
                entry.error,
                { entry.error = "" },
                {},
                { application.offerRecovery("") },
            ) {
                addServer(it)
            }
        } else if (
            shown != null &&
                auth != null &&
                !signedIn &&
                tab !in listOf("Servers", "GlobalDirect", "GlobalNotifications")
        ) {
            SignIn(
                client,
                shown,
                auth,
                authState,
                onBack = { tab = "Servers" },
                onSwitch = { adding = true },
                onRecovery = { application.offerRecovery("") },
                onSignedIn = { authRenewal++ },
            )
        } else {
            Box(Modifier.fillMaxSize()) {
                CompositionLocalProvider(
                    LocalAccountScope provides scope,
                    LocalOpenProfile provides { id -> scope?.let { profileOf = it.account to id } },
                    LocalOpenExternalProfile provides { externalAuthor = it },
                ) {
                    if (!showingConversation || revealingChannels)
                        when (tab) {
                            "Chats",
                            "Direct" ->
                                if (scope != null && shown != null)
                                    conversationStates.SaveableStateProvider(
                                        "${scope.account.serverId}/${scope.account.userId}/$tab"
                                    ) {
                                        ConversationList(
                                            scope,
                                            shown,
                                            rememberServerIdentity(client, shown),
                                            appError = feedback,
                                            direct = tab == "Direct",
                                            onSettings = {
                                                settingsOrigin = tab
                                                tab = "Settings"
                                            },
                                            onOpen = { enterConversation(scope.account, it) },
                                            onOpenMessage = { channel, message ->
                                                enterConversation(scope.account, channel, message)
                                            },
                                            onProfile = { profileOf = scope.account to it },
                                        )
                                    }
                                else if (shown?.account != null)
                                    // The SDK opens an account once the server confirms it; until
                                    // then there is nothing of it to show.
                                    AccountConnecting { client.reconnectAccount(shown.account.id) }
                            "Servers" ->
                                ServerList(
                                    client,
                                    servers,
                                    shown?.server?.id,
                                    directCount =
                                        scopes.values.sumOf { account ->
                                            account.directs.rows.items.count {
                                                ConversationBadge.of(account.badges(it.channelId))
                                                    .unread
                                            }
                                        },
                                    notificationCount = inboxes.unread,
                                    demoShown = false,
                                    onAdd = { adding = true },
                                    onSelect = {
                                        conversationId = ""
                                        entry.select(it)
                                        tab = "Chats"
                                    },
                                    onDirect = { tab = "GlobalDirect" },
                                    onNotifications = { tab = "GlobalNotifications" },
                                    onDemo = {},
                                )
                            "GlobalNotifications" ->
                                GlobalNotifications(
                                    inboxes,
                                    scopes,
                                    serverNames,
                                    onBack = { tab = "Servers" },
                                    onOpen = ::enterConversation,
                                )
                            "GlobalDirect" ->
                                conversationStates.SaveableStateProvider("global/direct") {
                                    GlobalDirectMessages(
                                        scopes,
                                        serverNames,
                                        onBack = { tab = "Servers" },
                                        onProfile = { account, user ->
                                            profileOf = account to user
                                        },
                                        onOpen = ::enterConversation,
                                    )
                                }
                            "Settings" ->
                                if (scope != null)
                                    ClientSettings(
                                        scope,
                                        scope.metadata?.server?.name
                                            ?: shown
                                                ?.server
                                                ?.address
                                                ?.let(::addressLabel)
                                                .orEmpty(),
                                        measure = { client.diskUsage() },
                                        clearMedia = {
                                            // Every signed-in account's, as desktop clears them.
                                            scopes.values.forEach { it.session.clearMediaCache() }
                                        },
                                        onBack = { tab = settingsOrigin },
                                        onLogout = { signOut(scope.account) },
                                    )
                                else LaunchedEffect(Unit) { tab = settingsOrigin }
                            else -> Box(Modifier.fillMaxSize().hazeSource(LocalHaze.current))
                        }
                    if (tab != "Settings" && !showingConversation)
                        FloatingNavigation(
                            if (tab == "GlobalDirect" || tab == "GlobalNotifications") "Servers"
                            else tab,
                            onSelect = { tab = it },
                            Modifier.align(Alignment.BottomCenter)
                                .navigationBarsPadding()
                                .padding(16.dp),
                        )
                    if (showingConversation && scope != null)
                        ConversationRoute(
                            scope,
                            conversationId,
                            conversationFocus,
                            onBack = leaveConversation,
                            onRevealingChannels = { revealingChannels = it },
                        )
                }
            }
        }
        profileOf?.let { (account, id) ->
            val owner = scopes[account]
            if (owner == null) profileOf = null
            else
                UserProfileSheet(
                    owner,
                    id,
                    onDismiss = { profileOf = null },
                    onMessage = { user ->
                        profileOf = null
                        coroutines.launch {
                            runCatching { owner.session.operations().openDirectConversation(user) }
                                .getOrNull()
                                ?.let { it.value as? FfiOperationValue.Direct }
                                ?.let { enterConversation(account, it.value.id) }
                        }
                    },
                )
        }
        externalAuthor?.let { ExternalProfileSheet(it) { externalAuthor = null } }
        if (feedback.isNotBlank() && signedIn)
            FeedbackPill(
                feedback,
                { feedback = "" },
                Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(12.dp),
            )
        // A first-time setup that ended (or could not start) has no form left to show its error.
        else if (entry.error.isNotBlank() && setup == null && servers.isNotEmpty() && !adding)
            FeedbackPill(
                entry.error,
                { entry.error = "" },
                Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(12.dp),
            )
    }
    if (adding)
        ModalBottomSheet(onDismissRequest = { adding = false }) {
            AddServerForm(
                entry.opening,
                entry.error,
                modifier = Modifier.padding(horizontal = 24.dp).navigationBarsPadding(),
            ) {
                addServer(it) { adding = false }
            }
            Spacer(Modifier.height(24.dp))
        }
}

/** The sign-in screen for a saved server, through that server's own authentication owner. */
@Composable
private fun SignIn(
    client: FfiClient,
    shown: ShownServer,
    auth: FfiAuth,
    state: FfiAuthState?,
    onBack: () -> Unit,
    onSwitch: () -> Unit,
    onRecovery: () -> Unit,
    onSignedIn: () -> Unit,
) {
    val identity = rememberServerIdentity(client, shown)
    val scope = rememberCoroutineScope()
    var busy by remember(auth) { mutableStateOf(false) }
    var error by remember(auth) { mutableStateOf("") }
    // A private server asks for its shared password first, as discovery said, until it accepts one.
    var unlocked by remember(auth) { mutableStateOf(false) }
    val locked =
        state == FfiAuthState.NEEDS_SERVER_PASSWORD ||
            (identity.private && !unlocked && state == FfiAuthState.SIGNED_OUT)
    fun run(step: String, action: suspend () -> Unit) {
        if (busy) return
        busy = true
        error = ""
        scope.launch {
            try {
                action()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Exception) {
                logAccountFailure(step, failure)
                if (failure.accessRequired) unlocked = false
                error =
                    if (step == "server password") serverPasswordFailureText(failure)
                    else authFailureText(failure)
            } finally {
                busy = false
            }
        }
    }
    Authentication(
        name = identity.name,
        address = shown.server.address,
        step = if (locked) AuthStep.Locked else state?.authStep() ?: AuthStep.Starting,
        busy = busy || state == FfiAuthState.SIGNING_IN,
        error = error,
        onBack = onBack,
        onSwitch = onSwitch,
        onRecovery = onRecovery,
        onUnlock = { password ->
            run("server password") {
                auth.serverLogin(password)
                unlocked = true
            }
        },
        onCreateServer = {},
        onSignIn = { username, password, register ->
            run("sign in") {
                val account = shown.account?.id
                if (state == FfiAuthState.SIGNED_OUT && account != null) {
                    // Desktop's rule: a signed-out account's own handle has no credentials left,
                    // so it signs in through the server's and checks it is the same person.
                    val server = client.auth(shown.server.id)
                    try {
                        signIn(server, username, password, register, expected = account)
                    } finally {
                        server.close()
                    }
                } else signIn(auth, username, password, register)
                onSignedIn()
            }
        },
    )
}

/** The open conversation of the account it was opened from. */
@Composable
private fun ConversationRoute(
    scope: AccountScope,
    channelId: String,
    focus: String,
    onBack: () -> Unit,
    onRevealingChannels: (Boolean) -> Unit,
) {
    key(scope, channelId, focus) {
        ConversationScreen(
            scope,
            channelId,
            onBack,
            onRevealingChannels,
            focusMessage = focus.ifEmpty { null },
        )
    }
}

/** An account whose server has not confirmed it yet: say so, and offer to try again now. */
@Composable
private fun AccountConnecting(onRetry: () -> Unit) {
    Box(Modifier.fillMaxSize().statusBarsPadding(), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            CircularProgressIndicator(Modifier.size(28.dp), strokeWidth = 2.dp)
            Text(
                ui(R.string.reconnecting),
                Modifier.padding(top = 16.dp),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            TextButton(onClick = { runCatching(onRetry) }) { Text(ui(R.string.retry)) }
        }
    }
}
