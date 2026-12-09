package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.SecretBytes
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Transient native form inputs; the setup capability owns registration and creation semantics. */
private class SetupOwner(val username: String, val password: SecretBytes)

/** Uses the existing account/server-name forms without treating bootstrap login as a session. */
@Composable
internal fun SdkServerSetup(
    client: FfiClient,
    address: String,
    setup: FfiServerSetup,
    onBack: () -> Unit,
    onConfigured: (FfiAddedServer) -> Unit,
) {
    var owner by remember(setup) { mutableStateOf<SetupOwner?>(null) }
    var registration by remember(setup) { mutableStateOf(false) }
    var busy by remember(setup) { mutableStateOf(false) }
    var error by remember(setup) { mutableStateOf("") }
    var notice by remember(setup) { mutableStateOf("") }
    var outcome by remember(setup) { mutableStateOf<FfiServerSetupOutcome?>(null) }
    var configured by remember(setup) { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val result = outcome
    if (result != null) {
        ServerSetupOutcome(
            result = result,
            configured = configured,
            busy = busy,
            error = error,
            onBack = onBack,
            onCheck = {
                busy = true
                error = ""
                scope.launch {
                    try {
                        client.discover(address)
                        configured = true
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (failure: Exception) {
                        error = accountFailureMessage(failure)
                    } finally {
                        busy = false
                    }
                }
            },
            onContinue = {
                busy = true
                error = ""
                scope.launch {
                    try {
                        val added = client.addServer(address, unixMicrosNow())
                        client.rememberPlace(FfiLastPlace.Server(added.id))
                        onConfigured(added)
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
        return
    }
    Column {
        if (notice.isNotBlank()) Text(notice, Modifier.padding(24.dp))
        AuthenticationForm(
            identity = "${setup.serverId()}/${owner != null}",
            name = ui(R.string.sdk_initial_owner),
            address = address,
            fields = if (owner == null) SignInFields.ACCOUNT else SignInFields.SERVER_NAME,
            busy = busy,
            error = error,
            registration = registration,
            onRegistration = { registration = it },
            onBack = {
                if (owner == null) onBack()
                else {
                    owner = null
                    error = ""
                }
            },
            onSwitch = onBack,
            onRecovery = onBack,
            showRecovery = false,
            submitLabel = if (owner == null && !registration) ui(R.string.sdk_continue) else null,
            onSubmit = { username, password ->
                val originalOwner = owner
                val registering = registration
                if (originalOwner == null && !registering) {
                    owner = SetupOwner(username, SecretBytes(password.encodeToByteArray()))
                } else {
                    busy = true
                    error = ""
                    notice = ""
                    scope.launch {
                        try {
                            if (originalOwner == null) {
                                setup.registerOwner(
                                    username,
                                    SecretBytes(password.encodeToByteArray()),
                                )
                                registration = false
                                notice = ui(R.string.sdk_registration_complete)
                            } else {
                                outcome =
                                    setup.provision(
                                        originalOwner.username,
                                        originalOwner.password,
                                        FfiCreateServerRequest(
                                            name = username,
                                            iconBlob = null,
                                            iconFormat = null,
                                            password = null,
                                            public = true,
                                        ),
                                    )
                                owner = null
                            }
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (failure: Exception) {
                            error = accountFailureMessage(failure)
                            if (failure is FfiServerSetupException.RegistrationUnknown) {
                                registration = false
                            }
                        } finally {
                            busy = false
                        }
                    }
                }
            },
        )
    }
}

/** Actual creation evidence and temporary-credential cleanup are separate visible outcomes. */
@Composable
internal fun ServerSetupOutcome(
    result: FfiServerSetupOutcome,
    configured: Boolean,
    busy: Boolean,
    error: String,
    onBack: () -> Unit,
    onCheck: () -> Unit,
    onContinue: () -> Unit,
) {
    Column(
        Modifier.fillMaxSize().systemBarsPadding().padding(24.dp).testTag("server-setup-outcome"),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(ui(R.string.create_server), style = MaterialTheme.typography.headlineLarge)
        Text(
            when (val value = result.result) {
                is FfiServerSetupResult.Created -> ui(R.string.sdk_setup_created)
                FfiServerSetupResult.AlreadyConfigured -> ui(R.string.sdk_server_already_configured)
                is FfiServerSetupResult.Unknown -> ui(R.string.sdk_setup_unknown)
                is FfiServerSetupResult.AuthenticationFailed -> accountFailureMessage(value.reason)
                is FfiServerSetupResult.NotDispatched -> ui(R.string.sdk_setup_not_dispatched)
                is FfiServerSetupResult.Rejected -> accountFailureMessage(value.reason)
                FfiServerSetupResult.Unsupported -> ui(R.string.sdk_account_unsupported)
            }
        )
        when (result.credentials) {
            FfiSetupCredentialCleanup.UNCONFIRMED ->
                Text(ui(R.string.sdk_setup_cleanup_unconfirmed))
            FfiSetupCredentialCleanup.UNSUPPORTED ->
                Text(ui(R.string.sdk_setup_cleanup_unsupported))
            else -> Unit
        }
        if (configured) Text(ui(R.string.sdk_setup_discovery_complete))
        if (error.isNotBlank()) Text(error, color = MaterialTheme.colorScheme.error)
        val canContinue =
            configured ||
                result.result is FfiServerSetupResult.Created ||
                result.result is FfiServerSetupResult.AlreadyConfigured
        if (canContinue) {
            Button(onClick = onContinue, enabled = !busy) {
                Text(ui(R.string.sdk_continue_to_sign_in))
            }
        } else {
            Button(onClick = onCheck, enabled = !busy) { Text(ui(R.string.sdk_check_server)) }
        }
        TextButton(onClick = onBack, enabled = !busy) { Text(ui(R.string.your_servers)) }
    }
}
