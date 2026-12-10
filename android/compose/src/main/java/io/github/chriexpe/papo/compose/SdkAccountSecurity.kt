package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewModelScope
import com.papo.sdk.SecretBytes
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

private class SdkPasswordFields(session: FfiSession) : SdkOperationForm(session) {
    var password by mutableStateOf("")
    var repeated by mutableStateOf("")

    fun clearPasswords() {
        password = ""
        repeated = ""
    }

    fun save() {
        if (!canSubmit) return
        val original = password.toByteArray(Charsets.UTF_8)
        submit(acknowledged = ::clearPasswords) {
            try {
                it.changePassword(SecretBytes(original))
            } finally {
                original.fill(0)
            }
        }
    }

    override fun onCleared() {
        clearPasswords()
        super.onCleared()
    }
}

@Composable
internal fun SdkPasswordDialog(session: FfiSession, onDismiss: () -> Unit) {
    val form = rememberSdkForm(session, "account-password") { SdkPasswordFields(session) }
    val dismiss = {
        if (!form.busy && !form.unknown) {
            form.clearPasswords()
            form.edited()
        }
        onDismiss()
    }
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(ui(R.string.change_password)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedTextField(
                    form.password,
                    {
                        form.edited()
                        form.password = it
                    },
                    label = { Text(ui(R.string.new_password)) },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    enabled = !form.busy && !form.unknown,
                )
                OutlinedTextField(
                    form.repeated,
                    { form.repeated = it },
                    label = { Text(ui(R.string.repeat_password)) },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    enabled = !form.busy && !form.unknown,
                )
                SdkOperationStatus(form)
            }
        },
        confirmButton = {
            if (form.acknowledged) TextButton(onClick = dismiss) { Text(ui(R.string.done)) }
            else
                TextButton(
                    enabled =
                        form.canSubmit &&
                            form.password.codePointCount(0, form.password.length) >= 8 &&
                            form.password == form.repeated,
                    onClick = form::save,
                ) {
                    Text(ui(R.string.change_password))
                }
        },
        dismissButton = { TextButton(onClick = dismiss) { Text(ui(R.string.cancel)) } },
    )
}

private class SdkDeviceFields(session: FfiSession) : SdkOperationForm(session) {
    var response by mutableStateOf<FfiConnectedDevices?>(null)
        private set

    var loading by mutableStateOf(false)
        private set

    var readFailure by mutableStateOf<Exception?>(null)
        private set

    fun load() {
        if (loading) return
        loading = true
        readFailure = null
        viewModelScope.launch {
            try {
                val result = session.auth().use { it.connectedDevices() }
                if (session.isClosed()) throw FfiException.Closed()
                if (session.generation() != result.generation) throw FfiException.Superseded()
                response = result
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                readFailure = failure
            } finally {
                loading = false
            }
        }
    }
}

@Composable
internal fun SdkSessionSettings(session: FfiSession, serverName: String) {
    val form = rememberSdkForm(session, "connected-devices") { SdkDeviceFields(session) }
    var selected by remember(session) { mutableStateOf<FfiConnectedDevice?>(null) }
    LaunchedEffect(form) { form.load() }
    LazyColumn(
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Text(
                ui(R.string.signed_in_to_1_s, serverName),
                style = MaterialTheme.typography.titleMedium,
            )
        }
        item {
            Text(
                ui(R.string.sessions_metadata_description),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (form.loading) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        form.readFailure?.let { item { SettingsError(operationFailureMessage(it), form::load) } }
        itemsIndexed(
            form.response?.devices.orEmpty(),
            key = { index, value -> value.id ?: "unknown-$index" },
        ) { _, device ->
            SettingsCard {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        device.id?.let { ui(R.string.session_short, it.takeLast(8)) }
                            ?: ui(R.string.unknown),
                        style = MaterialTheme.typography.titleMedium,
                    )
                    device.createdAt?.let { Text(ui(R.string.created_at, recoveryExpiry(it))) }
                    device.expiresAt?.let {
                        Text(
                            ui(R.string.expires_at, recoveryExpiry(it)),
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    TextButton(
                        enabled = device.id != null && !form.loading,
                        onClick = { selected = device },
                    ) {
                        Text(ui(R.string.end_session))
                    }
                }
            }
        }
        if (!form.loading && form.response != null)
            item {
                if (form.response!!.devices == null) Text(ui(R.string.sdk_devices_unknown))
                else if (form.response!!.devices!!.isEmpty())
                    Text(ui(R.string.the_server_returned_no_active_sessions))
            }
        item {
            OutlinedButton(enabled = !form.loading, onClick = form::load) {
                Text(ui(R.string.refresh_sessions))
            }
        }
    }
    selected?.id?.let { id ->
        val revoke = rememberSdkForm(session, "revoke-connection/$id") { SdkOperationForm(session) }
        AlertDialog(
            onDismissRequest = { selected = null },
            title = { Text(ui(R.string.end_this_session)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(ui(R.string.end_session_confirmation, id.takeLast(8)))
                    SdkOperationStatus(revoke)
                    if (revoke.acknowledged && form.readFailure != null)
                        SettingsError(ui(R.string.sdk_revoke_refresh_warning), form::load)
                }
            },
            confirmButton = {
                if (revoke.acknowledged)
                    TextButton(onClick = { selected = null }) { Text(ui(R.string.done)) }
                else
                    TextButton(
                        enabled = revoke.canSubmit,
                        onClick = {
                            revoke.submit(
                                accept = {
                                    form.load()
                                    false
                                }
                            ) {
                                it.revokeConnection(id)
                            }
                        },
                    ) {
                        Text(ui(R.string.end_session))
                    }
            },
            dismissButton = {
                TextButton(onClick = { selected = null }) { Text(ui(R.string.cancel)) }
            },
        )
    }
}
