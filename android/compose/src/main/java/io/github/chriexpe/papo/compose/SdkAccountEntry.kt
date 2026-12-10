package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.states
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.onCompletion
import kotlinx.coroutines.launch

/**
 * One native authentication form and its SDK observation. The SDK owns credentials, restoration and
 * registration; the parent accepts ownership of the exact verified session on completion, including
 * closing it when a newer native navigation intent supersedes this entry.
 */
@Composable
internal fun SdkAccountEntry(
    client: FfiClient,
    server: FfiSavedServer,
    account: FfiSavedAccount?,
    name: String,
    onBack: () -> Unit,
    onSwitch: () -> Unit,
    onRecovery: () -> Unit,
    onSignedIn: (FfiSession) -> Unit,
) {
    key(client, server.id, account?.id) {
        AccountEntryForm(client, server, account, name, onBack, onSwitch, onRecovery, onSignedIn)
    }
}

@Composable
private fun AccountEntryForm(
    client: FfiClient,
    server: FfiSavedServer,
    account: FfiSavedAccount?,
    name: String,
    onBack: () -> Unit,
    onSwitch: () -> Unit,
    onRecovery: () -> Unit,
    onSignedIn: (FfiSession) -> Unit,
) {
    val opened = remember {
        try {
            Result.success(
                if (account == null) client.auth(server.id) else client.accountAuth(account.id)
            )
        } catch (failure: Exception) {
            Result.failure(failure)
        }
    }
    val auth = opened.getOrNull()
    DisposableEffect(auth) { onDispose { auth?.close() } }
    var state by remember { mutableStateOf(auth?.state()) }
    var busy by remember { mutableStateOf(false) }
    var error by remember {
        mutableStateOf(opened.exceptionOrNull()?.let(::accountFailureMessage).orEmpty())
    }
    var ended by remember { mutableStateOf(auth == null) }
    var handedOff by remember { mutableStateOf(false) }
    var registration by rememberSaveable { mutableStateOf(false) }
    val deliverSession by rememberUpdatedState(onSignedIn)
    val scope = rememberCoroutineScope()
    val lifecycle = LocalLifecycleOwner.current
    DisposableEffect(auth, lifecycle) {
        val collection =
            auth
                ?.states()
                ?.onCompletion { cause ->
                    if (cause == null) {
                        ended = true
                        error = ui(R.string.sdk_account_observation_ended)
                    }
                }
                ?.collectWhileActive(
                    lifecycle,
                    onFailure = {
                        ended = true
                        error = accountFailureMessage(it)
                    },
                    apply = { state = it },
                )
        onDispose { collection?.cancel() }
    }
    LaunchedEffect(auth, state, ended, busy, handedOff) {
        if (state == FfiAuthState.READY && !ended && !busy && !handedOff && account != null) {
            var restored: FfiSession? = null
            try {
                restored = client.waitForSession(account.id)
                currentCoroutineContext().ensureActive()
                handedOff = true
                deliverSession(restored)
                restored = null
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                error = accountFailureMessage(failure)
                ended = true
            } finally {
                restored?.close()
            }
        }
    }
    val fields =
        when {
            ended -> SignInFields.ACCOUNT
            state == FfiAuthState.RESTORING || state == FfiAuthState.READY ->
                SignInFields.CONNECTING
            state == FfiAuthState.NEEDS_SERVER_PASSWORD -> SignInFields.SERVER_PASSWORD
            else -> SignInFields.ACCOUNT
        }
    val displayedError = error.ifBlank {
        when (state) {
            FfiAuthState.NEEDS_SERVER -> ui(R.string.recovery_network)
            FfiAuthState.UNSUPPORTED -> ui(R.string.sdk_account_unsupported)
            else -> ""
        }
    }
    AuthenticationForm(
        identity = account?.id ?: server.id,
        name = name,
        address = server.address,
        fields = fields,
        busy = busy || !ended && state == FfiAuthState.SIGNING_IN,
        error = displayedError,
        registration = registration,
        onRegistration = { registration = it },
        submitEnabled = !ended && state != FfiAuthState.UNSUPPORTED,
        onBack = onBack,
        onSwitch = onSwitch,
        onRecovery = onRecovery,
        onSubmit = submit@{ username, password ->
                val original = auth ?: return@submit
                if (busy || ended || handedOff) return@submit
                val unlocking = fields == SignInFields.SERVER_PASSWORD
                val registering = registration
                busy = true
                error = ""
                scope.launch {
                    var signedIn: FfiSession? = null
                    try {
                        if (unlocking) {
                            original.serverLogin(password)
                        } else {
                            if (registering) {
                                try {
                                    original.register(username, password)
                                } catch (failure: FfiAuthException.Failed) {
                                    if (
                                        failure.classification == FfiAuthFailure.NO_RESPONSE ||
                                            failure.reason is FfiException.Timeout
                                    ) {
                                        registration = false
                                        error = ui(R.string.sdk_registration_unknown)
                                        return@launch
                                    }
                                    throw failure
                                }
                                registration = false
                            }
                            signedIn = original.login(username, password, unixMicrosNow())
                            currentCoroutineContext().ensureActive()
                            handedOff = true
                            deliverSession(signedIn)
                            signedIn = null
                        }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (failure: Exception) {
                        error = accountFailureMessage(failure)
                        if (handedOff) ended = true
                    } finally {
                        signedIn?.close()
                        busy = false
                    }
                }
            },
    )
}

internal fun unixMicrosNow(): Long = System.currentTimeMillis() * 1_000L
