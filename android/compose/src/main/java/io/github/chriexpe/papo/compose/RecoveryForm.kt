package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * Tokens and passwords deliberately use remember, never saved instance state, preferences,
 * navigation arguments or the diagnostic action stream.
 */
@Composable
internal fun RecoveryForm(
    initialLink: String,
    initialServer: String,
    serverHint: (String) -> String?,
    recover: suspend (String, String, String) -> Unit,
    failureText: (Exception) -> String,
    onDismiss: () -> Unit,
    linkValidationAvailable: Boolean = true,
) {
    var link by remember { mutableStateOf(initialLink) }
    var server by remember { mutableStateOf(initialServer) }
    var password by remember { mutableStateOf("") }
    var confirmation by remember { mutableStateOf("") }
    var error by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var success by remember { mutableStateOf(false) }
    val hint = remember(link) { serverHint(link) }
    val scope = rememberCoroutineScope()
    Dialog(
        onDismissRequest = { if (!busy) onDismiss() },
        properties =
            DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            Column(
                Modifier.fillMaxSize()
                    .navigationBarsPadding()
                    .imePadding()
                    .testTag("account-recovery")
            ) {
                SettingsHeader(ui(R.string.account_recovery), onDismiss, enabled = !busy)
                Column(
                    Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(24.dp),
                    verticalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    if (success) {
                        Icon(Icons.Outlined.CheckCircle, null)
                        Text(
                            ui(R.string.password_updated),
                            style = MaterialTheme.typography.headlineSmall,
                        )
                        Text(ui(R.string.recovery_completed_description))
                        Button(onClick = onDismiss) { Text(ui(R.string.back_to_sign_in)) }
                    } else {
                        Text(ui(R.string.use_the_single_use_link_provided_by_your_server_owner))
                        OutlinedTextField(
                            link,
                            {
                                link = it
                                error = ""
                            },
                            Modifier.fillMaxWidth().testTag("recovery-link"),
                            label = { Text(ui(R.string.recovery_link)) },
                            enabled = !busy,
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                            isError = linkValidationAvailable && link.isNotBlank() && hint == null,
                        )
                        if (!hint.isNullOrBlank())
                            Text(
                                ui(R.string.this_link_belongs_to_1_s, hint),
                                style = MaterialTheme.typography.bodySmall,
                            )
                        OutlinedTextField(
                            server,
                            {
                                server = it
                                error = ""
                            },
                            Modifier.fillMaxWidth().testTag("recovery-server"),
                            label = { Text(ui(R.string.server_address)) },
                            enabled = !busy,
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                        )
                        Text(
                            ui(R.string.recovery_server_confirmation),
                            style = MaterialTheme.typography.bodySmall,
                        )
                        OutlinedTextField(
                            password,
                            { password = it },
                            Modifier.fillMaxWidth().testTag("recovery-password"),
                            label = { Text(ui(R.string.new_password)) },
                            singleLine = true,
                            enabled = !busy,
                            visualTransformation = PasswordVisualTransformation(),
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                        )
                        OutlinedTextField(
                            confirmation,
                            { confirmation = it },
                            Modifier.fillMaxWidth().testTag("recovery-confirmation"),
                            label = { Text(ui(R.string.confirm_password)) },
                            singleLine = true,
                            enabled = !busy,
                            visualTransformation = PasswordVisualTransformation(),
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                            isError = confirmation.isNotBlank() && password != confirmation,
                        )
                        if (error.isNotBlank())
                            Text(
                                error,
                                color = MaterialTheme.colorScheme.error,
                                modifier = Modifier.testTag("recovery-error"),
                            )
                        Button(
                            enabled =
                                !busy &&
                                    (if (linkValidationAvailable) hint != null
                                    else link.isNotBlank()) &&
                                    server.isNotBlank() &&
                                    password.isNotEmpty() &&
                                    password == confirmation,
                            onClick = {
                                busy = true
                                error = ""
                                val originalServer = server.trim()
                                val originalLink = link.trim()
                                val originalPassword = password
                                scope.launch {
                                    try {
                                        recover(originalServer, originalLink, originalPassword)
                                        password = ""
                                        confirmation = ""
                                        link = ""
                                        success = true
                                    } catch (e: CancellationException) {
                                        throw e
                                    } catch (e: Exception) {
                                        error = failureText(e)
                                    } finally {
                                        busy = false
                                    }
                                }
                            },
                            modifier = Modifier.fillMaxWidth().testTag("recover-account"),
                        ) {
                            if (busy)
                                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                            else Text(ui(R.string.reset_password))
                        }
                    }
                }
            }
        }
    }
}
