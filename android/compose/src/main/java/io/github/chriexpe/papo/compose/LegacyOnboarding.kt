package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import io.github.chriexpe.papo.core.Action

/** UI-only adapter for the old entry point. Delete with MainActivity's legacy route at E10. */
@Composable
internal fun LegacyAuthentication(
    server: ServerState,
    appError: String,
    onBack: () -> Unit,
    onSwitch: () -> Unit,
    onRecovery: () -> Unit,
    command: (Action) -> Unit,
) {
    var registration by rememberSaveable(server.url) { mutableStateOf(false) }
    AuthenticationForm(
        identity = server.url,
        name = server.name,
        address = server.url,
        fields =
            when {
                server.screen == "starting" -> SignInFields.CONNECTING
                server.locked -> SignInFields.SERVER_PASSWORD
                server.screen == "needs_server" -> SignInFields.SERVER_NAME
                else -> SignInFields.ACCOUNT
            },
        busy = server.busy,
        error = appError.ifBlank { server.error },
        registration = registration,
        onRegistration = { registration = it },
        onBack = onBack,
        onSwitch = onSwitch,
        onRecovery = onRecovery,
        onSubmit = { username, password ->
            command(
                when {
                    server.locked -> Action.Unlock(password)
                    server.screen == "needs_server" -> Action.CreateServer(username)
                    registration -> Action.Register(username, password)
                    else -> Action.Login(username, password)
                }
            )
        },
    )
}
