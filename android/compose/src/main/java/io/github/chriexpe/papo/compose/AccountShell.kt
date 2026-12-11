package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.papo.sdk.SecretBytes
import com.papo.sdk.ServerListDelivery
import com.papo.sdk.ServerListState
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiAuth
import com.papo.sdk.generated.FfiAuthException
import com.papo.sdk.generated.FfiAuthFailure
import com.papo.sdk.generated.FfiAuthState
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.FfiCreateServerRequest
import com.papo.sdk.generated.FfiDiscoveryException
import com.papo.sdk.generated.FfiDiscoveryFailure
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiLastPlace
import com.papo.sdk.generated.FfiProblemKind
import com.papo.sdk.generated.FfiRequestFailure
import com.papo.sdk.generated.FfiSavedAccount
import com.papo.sdk.generated.FfiSavedServer
import com.papo.sdk.generated.FfiServerSetup
import com.papo.sdk.generated.FfiServerSetupException
import com.papo.sdk.generated.FfiServerSetupResult
import com.papo.sdk.generated.canonicalServerAddress
import com.papo.sdk.generated.shownAccount
import com.papo.sdk.serverListDeliveries
import com.papo.sdk.states
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** A saved server and the account the SDK says it shows; no account means nobody signed in. */
internal data class ShownServer(val server: FfiSavedServer, val account: FfiSavedAccount?)

/** This Activity's image of the SDK registry, and whether its first image has arrived. */
@Stable
internal class Registry(val list: ServerListState) {
    var loaded by mutableStateOf(false)
        private set

    fun apply(delivery: ServerListDelivery) {
        list.apply(delivery)
        loaded = true
    }
}

/**
 * The collection runs while the screen is started and ends with the composition; a replacement
 * client gets a fresh image.
 */
@Composable
internal fun rememberServerList(client: FfiClient, onFailure: (Exception) -> Unit): Registry {
    val owner = LocalLifecycleOwner.current
    val registry = remember(client) { Registry(ServerListState()) }
    DisposableEffect(client, owner) {
        val collection =
            client.serverListDeliveries().collectWhileActive(owner, onFailure = onFailure) {
                registry.apply(it)
            }
        onDispose {
            collection.cancel()
            registry.list.close()
        }
    }
    return registry
}

/** The shown account of each saved server, in the registry's order. */
internal fun ServerListState.shownServers(): List<ShownServer> =
    servers.items.map { server ->
        ShownServer(server, runCatching { shownAccount(accounts.items, server.id) }.getOrNull())
    }

/**
 * The authentication capability for what a server shows: its shown account when there is one,
 * otherwise the server's sign-in entry; a new [renewal] opens it again (after a sign-in, whose new
 * session the earlier handle does not follow). Like a session wrapper, it is left to its cleaner:
 * its state observation may still be opening on another thread when the composition leaves.
 */
@Composable
internal fun rememberAuth(client: FfiClient, shown: ShownServer, renewal: Int = 0): FfiAuth? =
    remember(client, shown.server.id, shown.account?.id, renewal) {
        runCatching {
            shown.account?.let { client.accountAuth(it.id) } ?: client.auth(shown.server.id)
        }
            .getOrNull()
    }

@Composable
internal fun FfiAuth.stateWithLifecycle(): State<FfiAuthState> =
    remember(this) { states().endQuietly() }.collectAsStateWithLifecycle(initialValue = state())

/**
 * Whether the account can show its conversations. Restoring and server-unavailable accounts keep
 * their cache-first chat; signed-out, expired and private-server states need the sign-in screen.
 */
internal val FfiAuthState.showsChat: Boolean
    get() =
        when (this) {
            FfiAuthState.READY,
            FfiAuthState.NEEDS_SERVER,
            FfiAuthState.RESTORING -> true
            else -> false
        }

/** The sign-in screen's step; the composable keeps its established fields for each. */
internal enum class AuthStep {
    Starting,
    Locked,
    Credentials,
    NameServer,
}

internal fun FfiAuthState.authStep(): AuthStep =
    when (this) {
        FfiAuthState.NEEDS_SERVER_PASSWORD -> AuthStep.Locked
        FfiAuthState.RESTORING -> AuthStep.Starting
        else -> AuthStep.Credentials
    }

/**
 * The initial configuration of an unconfigured server. It holds the original SDK setup capability
 * and, once entered, the owner's credentials in memory only until creation finishes or the flow is
 * abandoned. Nothing here is saved.
 */
internal class PendingSetup(val address: String, val setup: FfiServerSetup) {
    var owner by mutableStateOf<Pair<String, String>?>(null)
}

/**
 * Native form state for adding a server and its first-time setup. The registry, discovery,
 * provisioning and authentication all stay in the SDK; this only remembers which form is showing,
 * whether it is busy and what it failed with.
 */
@Stable
internal class AccountEntry(private val client: FfiClient, private val scope: CoroutineScope) {
    var opening by mutableStateOf(false)
        private set

    var error by mutableStateOf("")

    var setup by mutableStateOf<PendingSetup?>(null)
        private set

    var selectedServerId by mutableStateOf<String?>(null)
        private set

    fun restoreSelection() {
        scope.launch {
            val place = runCatching { client.rememberedPlace().place }.getOrNull()
            if (selectedServerId == null && place is FfiLastPlace.Server)
                selectedServerId = place.serverId
        }
    }

    fun select(serverId: String) {
        selectedServerId = serverId
        scope.launch { runCatching { client.rememberPlace(FfiLastPlace.Server(serverId)) } }
    }

    /**
     * Adds and selects a server. An already saved address is selected again rather than added
     * twice; an unconfigured server starts its first-time setup instead.
     */
    fun addServer(typed: String, known: List<FfiSavedServer>, onAdded: () -> Unit = {}) {
        val address = withDefaultScheme(typed)
        if (opening) return
        opening = true
        error = ""
        scope.launch {
            try {
                val canonical = runCatching { canonicalServerAddress(address).id }.getOrNull()
                val existing = known.firstOrNull { it.id == canonical }
                if (existing != null) select(existing.id)
                else select(client.addServer(address, nowMicros()).id)
                onAdded()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: FfiDiscoveryException.Failed) {
                logAccountFailure("add server", failure)
                if (failure.classification == FfiDiscoveryFailure.NOT_SET_UP) {
                    if (beginSetup(address)) onAdded()
                } else error = discoveryFailureText(failure)
            } catch (failure: Exception) {
                logAccountFailure("add server", failure)
                error = discoveryFailureText(failure)
            } finally {
                opening = false
            }
        }
    }

    /**
     * Starts first-time setup with a fresh SDK setup capability, or adds the server normally when
     * it has been configured since. Returns whether the server is now being set up or added.
     */
    private suspend fun beginSetup(address: String, owner: Pair<String, String>? = null): Boolean =
        try {
            setup =
                PendingSetup(address, client.prepareServerSetup(address)).also { it.owner = owner }
            true
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: FfiServerSetupException.AlreadyConfigured) {
            setup = null
            select(client.addServer(address, nowMicros()).id)
            true
        } catch (failure: Exception) {
            logAccountFailure("prepare setup", failure)
            setup = null
            error = setupFailureText(failure)
            false
        }

    /**
     * Resets a password with a recovery link on the server the person confirmed. The link's own
     * server hint must name that same server; the token goes only to the SDK's authentication for
     * it. A server not saved yet is added first, so its sign-in follows. Returns the problem to
     * show, or null when the password was changed.
     */
    suspend fun resetPassword(
        typedServer: String,
        raw: String,
        password: String,
        known: List<FfiSavedServer>,
    ): Int? {
        val link = readRecoveryLink(raw) ?: return R.string.invalid_recovery_link
        if (password.isEmpty()) return R.string.enter_a_new_password
        val address = withDefaultScheme(typedServer)
        val server =
            runCatching { canonicalServerAddress(address).id }.getOrNull()
                ?: return R.string.invalid_server_address
        val hinted = link.server?.let { runCatching { canonicalServerAddress(it).id }.getOrNull() }
        if (link.server != null && hinted != server)
            return R.string.select_the_server_this_recovery_link_belongs_to
        val saved = known.firstOrNull { it.id == server }?.id
        val serverId =
            try {
                saved ?: client.addServer(address, nowMicros()).id
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Exception) {
                logAccountFailure("recovery server", failure)
                return discoveryFailure(failure)
            }
        return try {
            client.auth(serverId).use { it.passwordReset(link.token, password) }
            select(serverId)
            null
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (failure: Exception) {
            logAccountFailure("recovery", failure)
            // A server added only for this attempt does not stay behind when it fails.
            if (saved == null) runCatching { client.removeServerIfEmpty(serverId) }
            resetFailure(failure)
        }
    }

    fun abandonSetup() {
        setup?.setup?.let {
            it.release()
            it.close()
        }
        setup = null
        error = ""
    }

    /**
     * Records the owner's credentials for creation. A new account is registered first, through the
     * setup's own SDK owner; registration never signs in by itself.
     */
    fun setupOwner(username: String, password: String, register: Boolean) {
        val pending = setup ?: return
        if (opening) return
        opening = true
        error = ""
        scope.launch {
            try {
                if (register) pending.setup.registerOwner(username, secret(password))
                pending.owner = username to password
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Exception) {
                logAccountFailure("setup owner", failure)
                error = setupFailureText(failure)
            } finally {
                opening = false
            }
        }
    }

    /**
     * Creates the server, then saves it and signs the owner in as an ordinary account. An uncertain
     * creation is never repeated: the flow ends and the next attempt rediscovers what the server
     * now reports.
     */
    fun createServer(name: String) {
        val pending = setup ?: return
        val (username, password) = pending.owner ?: return
        if (opening) return
        opening = true
        error = ""
        scope.launch {
            try {
                val outcome =
                    pending.setup.provision(
                        username,
                        secret(password),
                        // As before: a public server with no icon or shared password yet.
                        FfiCreateServerRequest(name, null, null, null, public = true),
                    )
                // The capability is spent after any outcome; a retry needs fresh discovery.
                when (val result = outcome.result) {
                    is FfiServerSetupResult.Created,
                    FfiServerSetupResult.AlreadyConfigured -> {
                        abandonSetup()
                        val added = client.addServer(pending.address, nowMicros())
                        select(added.id)
                        client.auth(added.id).use { signIn(it, username, password, false) }
                    }
                    // Wrong owner credentials: back to that step.
                    is FfiServerSetupResult.AuthenticationFailed -> {
                        abandonSetup()
                        if (beginSetup(pending.address)) error = authFailureText(result.reason)
                    }
                    // Refused or never sent: nothing was created, so the name can be tried again.
                    is FfiServerSetupResult.Rejected,
                    is FfiServerSetupResult.NotDispatched -> {
                        abandonSetup()
                        if (beginSetup(pending.address, pending.owner))
                            error = ui(R.string.sign_in_error_failed)
                    }
                    // Creation may have happened: never repeat it. Adding the server again shows
                    // what it now reports.
                    else -> {
                        abandonSetup()
                        error = ui(R.string.sign_in_error_failed)
                    }
                }
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Exception) {
                logAccountFailure("create server", failure)
                abandonSetup()
                error = setupFailureText(failure)
            } finally {
                opening = false
            }
        }
    }
}

/**
 * Signs in through one original authentication owner and shows the signed-in account on its server.
 * Registration is a separate backend step and never signs in by itself.
 */
/** A sign-in again that came back as another account: wrong credentials for this one. */
internal class OtherAccountException : Exception()

/**
 * Signs in (registering first when asked) and makes the account active. When [expected] names the
 * account signing in again, a sign-in as anyone else is refused as wrong credentials (desktop's
 * rule).
 */
internal suspend fun signIn(
    auth: FfiAuth,
    username: String,
    password: String,
    register: Boolean,
    expected: FfiAccountId? = null,
) {
    if (register) auth.register(username, password)
    val session = auth.login(username, password, nowMicros())
    try {
        if (expected != null && session.account() != expected) throw OtherAccountException()
        session.makeActive()
    } finally {
        session.close()
    }
}

/**
 * Records which account step failed and its typed category, as desktop's sign-in does. The SDK's
 * failure text is sanitized; credentials never reach it.
 */
internal fun logAccountFailure(step: String, failure: Exception) {
    android.util.Log.i("Papo", "$step failed: ${failure.javaClass.simpleName}: ${failure.message}")
}

internal fun nowMicros(): Long = System.currentTimeMillis() * 1_000

private fun secret(text: String) = SecretBytes(text.toByteArray())

internal fun discoveryFailureText(failure: Exception): String = ui(discoveryFailure(failure))

internal fun authFailureText(failure: Exception): String = ui(authFailure(failure))

/** The server's own password was refused; anything else keeps its sign-in wording. */
internal fun serverPasswordFailureText(failure: Exception): String =
    ui(serverPasswordFailure(failure))

private fun setupFailureText(failure: Exception): String = ui(setupFailure(failure))

/** The server refused sign-in until its shared password is given. */
internal val Exception.accessRequired: Boolean
    get() =
        this is FfiAuthException.Failed && classification == FfiAuthFailure.SERVER_ACCESS_REQUIRED

internal fun discoveryFailure(failure: Exception): Int =
    when {
        failure !is FfiDiscoveryException.Failed -> R.string.could_not_open_server
        failure.classification == FfiDiscoveryFailure.NOT_PAPO -> R.string.sign_in_error_not_papo
        failure.classification == FfiDiscoveryFailure.UNREACHABLE ->
            R.string.sign_in_error_unreachable
        failure.reason is FfiException.InvalidInput -> R.string.invalid_server_address
        else -> R.string.could_not_open_server
    }

internal fun authFailure(failure: Exception): Int =
    if (failure is OtherAccountException) R.string.sign_in_error_wrong_credentials
    else if (failure !is FfiAuthException.Failed) R.string.sign_in_error_failed
    else
        when (failure.classification) {
            FfiAuthFailure.SERVER_ACCESS_REQUIRED -> R.string.sign_in_error_wrong_server_password
            FfiAuthFailure.INVALID_CREDENTIALS -> R.string.sign_in_error_wrong_credentials
            FfiAuthFailure.BANNED -> R.string.sign_in_error_banned
            FfiAuthFailure.USERNAME_TAKEN -> R.string.sign_in_error_name_taken
            FfiAuthFailure.RATE_LIMITED -> R.string.sign_in_error_rate_limited
            FfiAuthFailure.NO_RESPONSE -> R.string.sign_in_error_no_response
            else ->
                if (failure.reason is FfiException.Credential) R.string.sign_in_error_keyring
                else R.string.sign_in_error_failed
        }

internal fun serverPasswordFailure(failure: Exception): Int =
    if (
        failure is FfiAuthException.Failed &&
            failure.classification in
                setOf(FfiAuthFailure.INVALID_CREDENTIALS, FfiAuthFailure.SERVER_ACCESS_REQUIRED)
    )
        R.string.sign_in_error_wrong_server_password
    else authFailure(failure)

/** A refused or failed reset, in the dialog's established wording. */
internal fun resetFailure(failure: Exception): Int {
    val auth = failure as? FfiAuthException.Failed
    val problem = ((auth?.reason as? FfiException.Request)?.reason as? FfiRequestFailure.Problem)
    return when {
        problem?.kind == FfiProblemKind.RESET_LINK_INVALID -> R.string.invalid_recovery_link
        auth?.classification == FfiAuthFailure.RATE_LIMITED -> R.string.recovery_rate_limited
        auth?.classification == FfiAuthFailure.NO_RESPONSE -> R.string.recovery_network
        else -> R.string.recovery_unavailable
    }
}

internal fun setupFailure(failure: Exception): Int =
    when (failure) {
        is FfiServerSetupException.Discovery -> discoveryFailure(failure.reason)
        is FfiServerSetupException.RegistrationRejected -> authFailure(failure.reason)
        else -> R.string.sign_in_error_failed
    }

/** Restores the last shown server once the registry has delivered its first image. */
@Composable
internal fun RestoreSelection(entry: AccountEntry) {
    LaunchedEffect(entry) { entry.restoreSelection() }
}

/** A value that becomes available once, for example a server's discovered name. */
@Composable
internal fun <T> rememberOnce(vararg keys: Any?, load: suspend () -> T?): T? =
    produceState<T?>(null, *keys) { value = runCatching { load() }.getOrNull() }.value
