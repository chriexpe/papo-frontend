package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** A pending confirmation captures its original target, rather than the currently selected row. */
internal sealed interface RemovalConfirmation {
    data class Server(val server: FfiSavedServer) : RemovalConfirmation

    data class Account(val account: FfiSavedAccount, val signOut: Boolean) : RemovalConfirmation
}

@Composable
internal fun SdkRemovalConfirmation(
    client: FfiClient,
    target: RemovalConfirmation,
    onDismiss: () -> Unit,
) {
    var busy by remember(target) { mutableStateOf(false) }
    var error by remember(target) { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    val signOut = (target as? RemovalConfirmation.Account)?.signOut == true
    // Capture this incarnation while the dialog opens, not after confirmation is delayed.
    val logoutAttempt =
        remember(client, target) {
            if (target is RemovalConfirmation.Account && target.signOut) {
                try {
                    Result.success(client.accountAuth(target.account.id))
                } catch (failure: Exception) {
                    Result.failure(failure)
                }
            } else null
        }
    val logoutAuth = logoutAttempt?.getOrNull()
    DisposableEffect(logoutAuth) { onDispose { logoutAuth?.close() } }
    val message = error.ifBlank {
        logoutAttempt?.exceptionOrNull()?.let(::accountFailureMessage).orEmpty()
    }
    val name =
        when (target) {
            is RemovalConfirmation.Server -> target.server.address
            is RemovalConfirmation.Account -> target.account.displayName ?: target.account.username
        }
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = { Text(if (signOut) ui(R.string.sign_out_2) else ui(R.string.remove_named, name)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    ui(
                        if (signOut) R.string.sdk_sign_out_description
                        else R.string.sdk_remove_description
                    )
                )
                if (message.isNotBlank()) Text(message, color = MaterialTheme.colorScheme.error)
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy && (!signOut || logoutAuth != null),
                onClick = {
                    busy = true
                    scope.launch {
                        try {
                            when (target) {
                                is RemovalConfirmation.Server ->
                                    client.removeServer(target.server.id)
                                is RemovalConfirmation.Account ->
                                    if (target.signOut) {
                                        logoutAuth?.logout()
                                    } else client.removeAccount(target.account.id)
                            }
                            onDismiss()
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (failure: Exception) {
                            error = accountFailureMessage(failure)
                        } finally {
                            busy = false
                        }
                    }
                },
            ) {
                Text(ui(if (signOut) R.string.sign_out else R.string.sdk_remove_from_device))
            }
        },
        dismissButton = {
            TextButton(enabled = !busy, onClick = onDismiss) { Text(ui(R.string.cancel)) }
        },
    )
}

/** Uses one SDK job verbatim; Kotlin owns only the busy state of the explicit button press. */
@Composable
internal fun SdkRemovalProgress(client: FfiClient, job: FfiRemovalJob) {
    var busy by remember(job.id) { mutableStateOf(false) }
    var error by remember(job.id) { mutableStateOf("") }
    var confirmForget by remember(job.id) { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    fun request(action: suspend () -> Unit) {
        busy = true
        error = ""
        scope.launch {
            try {
                action()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                error = accountFailureMessage(failure)
            } finally {
                busy = false
            }
        }
    }
    if (confirmForget) {
        AlertDialog(
            onDismissRequest = { if (!busy) confirmForget = false },
            title = { Text(ui(R.string.sdk_forget_locally)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(ui(R.string.sdk_forget_local_description))
                    if (error.isNotBlank()) Text(error, color = MaterialTheme.colorScheme.error)
                }
            },
            confirmButton = {
                TextButton(
                    enabled = !busy,
                    onClick = {
                        request {
                            client.forgetRemovalLocally(job.id)
                            confirmForget = false
                        }
                    },
                ) {
                    Text(ui(R.string.sdk_forget_locally))
                }
            },
            dismissButton = {
                TextButton(enabled = !busy, onClick = { confirmForget = false }) {
                    Text(ui(R.string.cancel))
                }
            },
        )
    }
    RemovalProgress(
        job = job,
        busy = busy,
        error = error,
        onRetryLocal = { request { client.retryRemovals() } },
        onRetryPush = { request { client.retryPushCleanup(job.id) } },
        onForget = { confirmForget = true },
    )
}

/** The completion of local removal never substitutes for evidence of remote push cleanup. */
@Composable
internal fun RemovalProgress(
    job: FfiRemovalJob,
    busy: Boolean,
    error: String,
    onRetryLocal: () -> Unit,
    onRetryPush: () -> Unit,
    onForget: () -> Unit,
) {
    Surface(shape = MaterialTheme.shapes.medium, tonalElevation = 2.dp) {
        Column(
            Modifier.fillMaxWidth().padding(16.dp).testTag("removal-${job.id}"),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(ui(R.string.sdk_removal_in_progress), style = MaterialTheme.typography.titleMedium)
            Text(
                when (val target = job.target) {
                    is FfiRemovalTarget.Account ->
                        ui(
                            R.string.sdk_cleanup_account_identity,
                            target.account.userId,
                            target.account.serverId,
                        )
                    is FfiRemovalTarget.Server ->
                        ui(R.string.sdk_cleanup_server_identity, target.serverId)
                    FfiRemovalTarget.Unsupported -> ui(R.string.sdk_account_unsupported)
                },
                style = MaterialTheme.typography.bodySmall,
            )
            Text(
                ui(
                    when (job.push) {
                        FfiPushCleanupStatus.NO_TRACKED_REGISTRATION ->
                            R.string.sdk_cleanup_no_registration
                        FfiPushCleanupStatus.PENDING -> R.string.sdk_cleanup_pending
                        FfiPushCleanupStatus.UNKNOWN -> R.string.sdk_cleanup_unknown
                        FfiPushCleanupStatus.REMOVED -> R.string.sdk_cleanup_removed
                        FfiPushCleanupStatus.LOCALLY_FORGOTTEN -> R.string.sdk_cleanup_forgotten
                        FfiPushCleanupStatus.UNSUPPORTED -> R.string.sdk_account_unsupported
                    }
                )
            )
            if (job.step != FfiRemovalStep.REMOTE_PUSH) {
                Text(ui(R.string.sdk_local_cleanup_in_progress))
            }
            if (job.failure != null) {
                Text(ui(R.string.sdk_local_cleanup_failed), color = MaterialTheme.colorScheme.error)
                TextButton(enabled = !busy, onClick = onRetryLocal) { Text(ui(R.string.retry)) }
            }
            if (
                job.step == FfiRemovalStep.REMOTE_PUSH &&
                    job.push in setOf(FfiPushCleanupStatus.PENDING, FfiPushCleanupStatus.UNKNOWN)
            ) {
                TextButton(enabled = !busy, onClick = onRetryPush) {
                    Text(ui(R.string.sdk_retry_cleanup))
                }
                TextButton(enabled = !busy, onClick = onForget) {
                    Text(ui(R.string.sdk_forget_locally))
                }
            }
            if (error.isNotBlank()) Text(error, color = MaterialTheme.colorScheme.error)
        }
    }
}
