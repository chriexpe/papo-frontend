package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.collectWhileActive
import com.papo.sdk.connectionStates
import com.papo.sdk.generated.*
import com.papo.sdk.states
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.onCompletion
import kotlinx.coroutines.launch

/** Owns one native sign-in screen. The supplied client owns credentials and restoration. */
@Composable
internal fun SdkAccountEntry(
    client: FfiClient,
    server: FfiSavedServer,
    account: FfiSavedAccount?,
    name: String,
    onBack: () -> Unit,
    onSwitch: () -> Unit,
    onRecovery: () -> Unit,
    onSignedIn: (FfiSession, String?) -> Unit,
    originalSession: FfiSession? = null,
    content: @Composable (FfiSession) -> Unit,
) {
    if (originalSession?.isClosed() == true) {
        AccountEntryUnavailable(ui(R.string.account_changed), onBack)
        return
    }
    val attempt =
        remember(client, server.id, account?.id, originalSession) {
            try {
                Result.success(
                    originalSession?.auth()
                        ?: if (account == null) {
                            client.auth(server.id)
                        } else client.accountAuth(account.id)
                )
            } catch (failure: Exception) {
                Result.failure(failure)
            }
        }
    val auth = attempt.getOrNull()
    if (auth == null) {
        AccountEntryUnavailable(accountFailureMessage(attempt.exceptionOrNull()), onBack)
        return
    }
    DisposableEffect(auth) { onDispose { auth.close() } }
    var state by remember(auth) { mutableStateOf(auth.state()) }
    var observationEnded by remember(auth) { mutableStateOf(false) }
    var session by remember(auth) { mutableStateOf<FfiSession?>(null) }
    var sessionFailure by remember(auth) { mutableStateOf("") }
    var error by remember(auth) { mutableStateOf("") }
    var notice by remember(auth) { mutableStateOf("") }
    var busy by remember(auth) { mutableStateOf(false) }
    var registration by rememberSaveable(server.id, account?.id?.userId) { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val lifecycle = LocalLifecycleOwner.current
    DisposableEffect(auth, lifecycle) {
        val collection =
            auth
                .states()
                .onCompletion { cause ->
                    if (cause == null) observationEnded = true
                }
                .collectWhileActive(
                    lifecycle,
                    onFailure = {
                        observationEnded = true
                        error = accountFailureMessage(it)
                    },
                    apply = { state = it },
                )
        onDispose { collection.cancel() }
    }
    LaunchedEffect(auth, state, observationEnded) {
        if (state == FfiAuthState.READY && !observationEnded && account != null) {
            sessionFailure = ""
            try {
                session = originalSession ?: client.waitForSession(account.id)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                sessionFailure = accountFailureMessage(failure)
            }
        } else {
            session = null
            sessionFailure = ""
        }
    }
    DisposableEffect(session) {
        val original = session
        onDispose { if (original !== originalSession) original?.close() }
    }
    if (originalSession != null && state != FfiAuthState.READY) {
        AccountEntryUnavailable(ui(R.string.account_changed), onBack)
        return
    }
    if (observationEnded) {
        AccountEntryUnavailable(
            error.ifBlank { ui(R.string.sdk_account_observation_ended) },
            onBack,
        )
        return
    }
    if (sessionFailure.isNotBlank()) {
        AccountEntryUnavailable(sessionFailure, onBack)
        return
    }
    if (state == FfiAuthState.READY)
        session?.let {
            if (it.isClosed()) AccountEntryUnavailable(ui(R.string.account_changed), onBack)
            else content(it)
            return
        }
    Column {
        if (notice.isNotBlank()) Text(notice, Modifier.padding(24.dp))
        if (state == FfiAuthState.NEEDS_SERVER) {
            Text(ui(R.string.sdk_account_unreachable), Modifier.padding(24.dp))
            if (account != null)
                TextButton(
                    enabled = !busy,
                    onClick = {
                        try {
                            client.reconnectAccount(account.id)
                        } catch (failure: Exception) {
                            error = accountFailureMessage(failure)
                        }
                    },
                ) {
                    Text(ui(R.string.retry))
                }
        }
        if (state == FfiAuthState.UNSUPPORTED) {
            AccountEntryUnavailable(ui(R.string.sdk_account_unsupported), onBack)
        } else {
            AuthenticationForm(
                identity = account?.id?.let { "${it.serverId}/${it.userId}" } ?: server.id,
                name = name,
                address = server.address,
                fields =
                    when (state) {
                        FfiAuthState.RESTORING,
                        FfiAuthState.READY -> SignInFields.CONNECTING
                        FfiAuthState.NEEDS_SERVER_PASSWORD -> SignInFields.SERVER_PASSWORD
                        else -> SignInFields.ACCOUNT
                    },
                busy = busy || state == FfiAuthState.SIGNING_IN,
                error = error,
                registration = registration,
                initialUsername = account?.username.orEmpty(),
                showRegistration = account == null,
                onRegistration = { registration = it },
                onBack = onBack,
                onSwitch = onSwitch,
                onRecovery = onRecovery,
                onSubmit = { username, password ->
                    busy = true
                    error = ""
                    notice = ""
                    val unlocking = state == FfiAuthState.NEEDS_SERVER_PASSWORD
                    val registering = registration
                    scope.launch {
                        try {
                            when {
                                unlocking -> auth.serverLogin(password)
                                registering -> {
                                    auth.register(username, password)
                                    registration = false
                                    notice = ui(R.string.sdk_registration_complete)
                                }
                                else -> {
                                    val signedIn = auth.login(username, password, unixMicrosNow())
                                    try {
                                        val warning =
                                            try {
                                                signedIn.makeActive()
                                                client.rememberPlace(FfiLastPlace.Server(server.id))
                                                null
                                            } catch (cancelled: CancellationException) {
                                                throw cancelled
                                            } catch (_: Exception) {
                                                ui(R.string.sdk_sign_in_selection_failed)
                                            }
                                        // The shell now owns this exact returned session wrapper.
                                        onSignedIn(signedIn, warning)
                                    } catch (failure: Exception) {
                                        signedIn.close()
                                        throw failure
                                    }
                                }
                            }
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (failure: Exception) {
                            error = accountFailureMessage(failure)
                        } finally {
                            busy = false
                        }
                    }
                },
            )
        }
    }
}

@Composable
internal fun AccountEntryUnavailable(message: String, onBack: () -> Unit) {
    Column(Modifier.fillMaxSize().systemBarsPadding().padding(24.dp)) {
        Text(message, color = MaterialTheme.colorScheme.error)
        TextButton(onClick = onBack) { Text(ui(R.string.your_servers)) }
    }
}

/** Transport wording never substitutes for authentication, history, or reading readiness. */
@Composable
internal fun SdkConnectionBanner(session: FfiSession) {
    var status by remember(session) { mutableStateOf<FfiConnectionStatus?>(null) }
    var failure by remember(session) { mutableStateOf("") }
    val lifecycle = LocalLifecycleOwner.current
    DisposableEffect(session, lifecycle) {
        val collection =
            session
                .connectionStates()
                .onCompletion { cause ->
                    if (cause == null) failure = ui(R.string.sdk_account_observation_ended)
                }
                .collectWhileActive(
                    lifecycle,
                    onFailure = { failure = accountFailureMessage(it) },
                    apply = { status = it },
                )
        onDispose { collection.cancel() }
    }
    val text =
        if (failure.isNotBlank()) failure
        else
            when (status?.state) {
                null,
                FfiConnectionState.Online -> ""
                FfiConnectionState.Connecting -> ui(R.string.connecting)
                is FfiConnectionState.Backoff -> ui(R.string.sdk_connection_retrying)
                FfiConnectionState.Offline -> ui(R.string.offline)
                FfiConnectionState.Unsupported -> ui(R.string.sdk_account_unsupported)
            }
    if (text.isNotBlank()) Text(text, Modifier.fillMaxWidth().padding(12.dp))
}

internal fun unixMicrosNow(): Long = System.currentTimeMillis() * 1_000L
