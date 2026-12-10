package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.ServerListDelivery
import com.papo.sdk.ServerListState
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** Native routes and exact-session screen lifetimes; registry and preferences stay SDK-owned. */
internal class SdkShellNavigation(val client: FfiClient) : ViewModel() {
    val registry = ServerListState()
    val entry = SdkServerOpening(client, viewModelScope)
    var loaded by mutableStateOf(false)
        private set

    var placeLoaded by mutableStateOf(false)
        private set

    var selectedServer by mutableStateOf<String?>(null)
        private set

    var selectedAccount by mutableStateOf<FfiAccountId?>(null)
        private set

    var tab by mutableStateOf("Chats")
        private set

    var settingsOrigin by mutableStateOf("Chats")
        private set

    var owner by mutableStateOf<SdkSessionOwner?>(null)
        private set

    var conversation by mutableStateOf<SdkConversationTarget?>(null)
        private set

    var requestedOpen by mutableStateOf<FfiTimelineOpen?>(null)
        private set

    var pendingChannel by mutableStateOf<String?>(null)
        private set

    var error by mutableStateOf("")
    var entryEpoch by mutableLongStateOf(0)
        private set

    private var closed = false
    private var loadingPlace = false
    private var selectionVersion = 0uL
    private var preferenceIntent = 0L
    private val preferenceWrites = Mutex()

    fun apply(delivery: ServerListDelivery) {
        if (closed) return
        registry.apply(delivery)
        loaded = true
        if (!placeLoaded && !loadingPlace) restorePlace()
        if (!placeLoaded || registry.version < selectionVersion) return
        if (selectedAccount != null && registry.accounts.items.none { it.id == selectedAccount }) {
            selectAfterRegistry(registry.servers.items.firstOrNull { it.id == selectedServer })
            return
        }
        owner?.takeIf { it.session.isClosed() }?.let(::sessionEnded)
        if (registry.servers.items.none { it.id == selectedServer }) {
            val first = registry.servers.items.firstOrNull()
            selectAfterRegistry(first)
        }
    }

    private fun restorePlace() {
        loadingPlace = true
        val intent = entryEpoch
        viewModelScope.launch {
            try {
                val remembered = client.rememberedPlace()
                if (intent != entryEpoch || closed) return@launch
                when (val place = remembered.place) {
                    is FfiLastPlace.Server -> {
                        val server = registry.servers.items.firstOrNull { it.id == place.serverId }
                        selectServer(server ?: registry.servers.items.firstOrNull(), false)
                        pendingChannel =
                            remembered.channels
                                .firstOrNull { it.account == selectedAccount }
                                ?.channelId
                    }
                    is FfiLastPlace.Direct -> {
                        selectServer(registry.servers.items.firstOrNull(), false)
                        tab = "GlobalDirect"
                        place.conversation?.let { saved ->
                            val server =
                                registry.servers.items.firstOrNull {
                                    it.id == saved.account.serverId
                                }
                            if (server != null) {
                                replaceOwner(null)
                                selectedServer = server.id
                                selectedAccount = saved.account
                                tryOpenSession(saved.account)
                                pendingChannel = saved.channelId
                            }
                        }
                    }
                    else -> selectServer(registry.servers.items.firstOrNull(), false)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (intent == entryEpoch && !closed) {
                    selectServer(registry.servers.items.firstOrNull(), false)
                    error = accountFailureMessage(failure)
                }
            } finally {
                placeLoaded = true
                loadingPlace = false
            }
        }
    }

    fun selectServer(server: FfiSavedServer?, remember: Boolean = true) {
        entryEpoch++
        val intent = entryEpoch
        val account = server?.let { shownAccount(registry.accounts.items, it.id) }
        selectionVersion = registry.version
        selectedServer = server?.id
        selectedAccount = account?.id
        tab = if (server == null && registry.removals.items.isNotEmpty()) "Servers" else "Chats"
        conversation = null
        pendingChannel = null
        requestedOpen = null
        error = ""
        val current = owner
        if (
            current == null ||
                current.session.isClosed() ||
                current.session.account() != account?.id
        ) {
            replaceOwner(null)
            account?.let { tryOpenSession(it.id) }
        }
        if (remember && server != null)
            savePreference(intent) { client.rememberPlace(FfiLastPlace.Server(server.id)) }
    }

    private fun selectAfterRegistry(server: FfiSavedServer?) {
        val previousTab = tab
        selectServer(server, false)
        if (previousTab in listOf("Servers", "GlobalDirect", "GlobalNotifications"))
            tab = previousTab
    }

    /** A newly committed server may be ahead of the already queued registry deliveries. */
    fun addedServer(server: FfiSavedServer, version: ULong) {
        selectServer(server)
        selectionVersion = version
    }

    private fun tryOpenSession(account: FfiAccountId) {
        try {
            replaceOwner(SdkSessionOwner(client.session(account), viewModelScope))
        } catch (_: FfiException.Unverified) {
            // The original account entry owns restoration and its typed readiness observation.
        } catch (_: FfiException.NotFound) {
            // The next registry image removes this account; no replacement is inferred.
        } catch (failure: Exception) {
            error = accountFailureMessage(failure)
        }
    }

    /** The caller transfers this wrapper even when its old entry has already been superseded. */
    fun signedIn(intent: Long, original: FfiSession) {
        if (closed || intent != entryEpoch || original.isClosed()) {
            original.close()
            return
        }
        viewModelScope.launch {
            var transferred = false
            try {
                preferenceWrites.withLock {
                    if (closed || intent != entryEpoch) return@withLock
                    val account = original.account()
                    var preferenceFailure: Exception? = null
                    try {
                        withContext(NonCancellable) { original.makeActive() }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (failure: Exception) {
                        preferenceFailure = failure
                    }
                    if (closed || intent != entryEpoch || original.isClosed()) return@withLock
                    selectionVersion = currentRegistryVersion()
                    selectedAccount = account
                    selectedServer = account.serverId
                    replaceOwner(SdkSessionOwner(original, viewModelScope))
                    entry.accountSaved()
                    transferred = true
                    // A verified sign-in survives failure to persist its optional native location.
                    try {
                        withContext(NonCancellable) {
                            client.rememberPlace(FfiLastPlace.Server(account.serverId))
                        }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (failure: Exception) {
                        preferenceFailure = failure
                    }
                    if (intent == entryEpoch)
                        preferenceFailure?.let { error = accountFailureMessage(it) }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (intent == entryEpoch) error = accountFailureMessage(failure)
            } finally {
                if (!transferred) {
                    original.close()
                    if (intent == entryEpoch && !closed) entryEpoch++
                }
            }
        }
    }

    fun selectTab(value: String) {
        entryEpoch++
        if (value == "Settings") settingsOrigin = tab
        tab = value
        conversation = null
        pendingChannel = null
        requestedOpen = null
        if (value == "GlobalDirect")
            savePreference(entryEpoch) { client.rememberPlace(FfiLastPlace.Direct(null)) }
        else if (value == "Chats" || value == "Direct") {
            val server = selectedServer
            if (server != null)
                savePreference(entryEpoch) { client.rememberPlace(FfiLastPlace.Server(server)) }
        }
    }

    fun back() {
        when {
            conversation != null -> closeConversation()
            tab == "Settings" -> selectTab(settingsOrigin)
            tab == "GlobalDirect" || tab == "GlobalNotifications" -> selectTab("Servers")
            tab != "Chats" -> selectTab("Chats")
        }
    }

    fun open(target: SdkConversationTarget, opening: FfiTimelineOpen? = null) {
        val original = owner ?: return
        if (original.session.isClosed()) return
        val account = original.session.account()
        entryEpoch++
        conversation = target
        requestedOpen = opening
        pendingChannel = null
        val place = tab
        savePreference(entryEpoch) {
            if (place == "GlobalDirect")
                client.rememberPlace(FfiLastPlace.Direct(FfiLastConversation(account, target.id)))
            else client.rememberChannel(account, target.id)
        }
    }

    /**
     * Global feature slots transfer an independently owned original wrapper with a resolved row.
     */
    fun openTransferred(
        original: FfiSession,
        target: SdkConversationTarget,
        opening: FfiTimelineOpen?,
    ) {
        if (closed || original.isClosed()) {
            original.close()
            error = ui(R.string.account_changed)
            return
        }
        var handled = false
        try {
            val version = currentRegistryVersion()
            val account = original.account()
            if (target is SdkConversationTarget.Direct && target.item.account != account) {
                original.close()
                handled = true
                error = ui(R.string.account_changed)
                return
            }
            entryEpoch++
            selectedAccount = account
            selectionVersion = version
            selectedServer = account.serverId
            val current = owner
            if (
                current != null &&
                    !current.session.isClosed() &&
                    current.session.account() == account
            )
                original.close()
            else replaceOwner(SdkSessionOwner(original, viewModelScope))
            handled = true
            if (tab != "GlobalDirect" && tab != "GlobalNotifications")
                tab = if (target.isDirect) "Direct" else "Chats"
            open(target, opening)
        } catch (failure: Exception) {
            if (!handled) original.close()
            error = accountFailureMessage(failure)
        }
    }

    fun resolveRemembered(target: SdkConversationTarget) {
        if (pendingChannel != target.id) return
        conversation = target
        pendingChannel = null
        if (tab != "GlobalDirect") tab = if (target.isDirect) "Direct" else "Chats"
    }

    fun openingHandled(value: FfiTimelineOpen?) {
        if (requestedOpen === value) requestedOpen = null
    }

    fun closeConversation() {
        entryEpoch++
        conversation = null
        requestedOpen = null
        pendingChannel = null
    }

    fun sessionEnded(original: SdkSessionOwner) {
        if (owner !== original) return
        entryEpoch++
        replaceOwner(null)
        conversation = null
        pendingChannel = null
    }

    private fun savePreference(intent: Long, write: suspend () -> Unit) {
        val preference = ++preferenceIntent
        viewModelScope.launch {
            try {
                preferenceWrites.withLock {
                    if (closed || preference != preferenceIntent) return@withLock
                    // An admitted FULL commit is awaited before any later preference write.
                    withContext(NonCancellable) { write() }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (intent == entryEpoch) error = accountFailureMessage(failure)
            }
        }
    }

    private fun replaceOwner(value: SdkSessionOwner?) {
        val previous = owner
        owner = value
        if (previous != null && previous !== value) {
            CoroutineScope(Dispatchers.Main.immediate).launch { previous.close() }
        }
    }

    private fun currentRegistryVersion(): ULong {
        val observation = client.observeServers()
        try {
            return observation.snapshot().version
        } finally {
            observation.cancel()
            observation.close()
        }
    }

    override fun onCleared() {
        closed = true
        entryEpoch++
        entry.close()
        replaceOwner(null)
        registry.close()
    }
}
