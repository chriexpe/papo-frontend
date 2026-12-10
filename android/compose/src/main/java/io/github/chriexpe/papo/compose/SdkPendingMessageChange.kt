package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch

/** The original native status slot, driven by the SDK's unsettled edit or deletion. */
@Composable
internal fun SdkPendingMessageChange(operation: FfiOperation?, onActions: () -> Unit) {
    val label = operation?.pendingChangeLabel() ?: return
    val failed =
        operation.state == FfiOperationState.FAILED ||
            operation.state == FfiOperationState.UNKNOWN ||
            operation.state == FfiOperationState.UNSUPPORTED
    Text(
        ui(label),
        style = MaterialTheme.typography.labelSmall,
        color =
            if (failed) MaterialTheme.colorScheme.error
            else MaterialTheme.colorScheme.onSurfaceVariant,
        modifier =
            Modifier.testTag("message-change-state")
                .clickable(
                    onClickLabel = ui(R.string.message_actions),
                    onClick = onActions,
                ),
    )
}

private fun FfiOperation.pendingChangeLabel(): Int? =
    when (kind) {
        is FfiOperationKind.Edit ->
            when (state) {
                FfiOperationState.FAILED -> R.string.sdk_edit_failed
                FfiOperationState.UNKNOWN -> R.string.sdk_edit_unknown
                FfiOperationState.SENT -> null
                FfiOperationState.UNSUPPORTED -> R.string.sdk_outgoing_unsupported
                else -> R.string.sdk_edit_saving
            }
        is FfiOperationKind.Delete ->
            when (state) {
                FfiOperationState.FAILED -> R.string.sdk_delete_failed
                FfiOperationState.UNKNOWN -> R.string.sdk_delete_unknown
                FfiOperationState.UNSUPPORTED -> R.string.sdk_outgoing_unsupported
                else -> R.string.sdk_delete_pending
            }
        else -> null
    }

/** Retry and discard name this original change; the SDK owns transitions and queue ordering. */
@Composable
internal fun SdkPendingChangeActions(
    owner: SdkSessionOwner,
    operation: FfiOperation?,
    onDismiss: () -> Unit,
) {
    if (
        operation == null ||
            operation.kind !is FfiOperationKind.Edit && operation.kind !is FfiOperationKind.Delete
    )
        return
    val state: SdkPendingChangeState =
        viewModel(owner, "message-change/${operation.id}") {
            SdkPendingChangeState(owner, operation.id)
        }
    val completed = remember(state) { state.completed }
    LaunchedEffect(state.completed) { if (state.completed > completed) onDismiss() }
    var retry by remember(operation.id) { mutableStateOf(false) }
    val unresolved =
        operation.state == FfiOperationState.FAILED || operation.state == FfiOperationState.UNKNOWN
    if (unresolved && !state.busy) {
        if (outgoingCanRetry(operation))
            SheetAction(ui(R.string.retry), Icons.Outlined.Refresh) { retry = true }
        SheetAction(
            ui(
                if (operation.kind is FfiOperationKind.Edit) R.string.sdk_discard_edit
                else R.string.sdk_dismiss_deletion
            ),
            Icons.Outlined.DeleteOutline,
        ) {
            state.discard()
        }
    }
    if (state.busy)
        CircularProgressIndicator(Modifier.padding(16.dp).size(18.dp), strokeWidth = 2.dp)
    if (state.failed)
        Text(
            ui(R.string.sdk_change_action_failed),
            Modifier.padding(16.dp),
            color = MaterialTheme.colorScheme.error,
        )
    if (retry)
        AlertDialog(
            onDismissRequest = { retry = false },
            title = { Text(ui(R.string.sdk_retry_change_title)) },
            text = {
                Text(
                    ui(
                        if (operation.state == FfiOperationState.UNKNOWN)
                            R.string.sdk_retry_change_unknown
                        else R.string.sdk_retry_change
                    )
                )
            },
            confirmButton = {
                TextButton(
                    enabled = !state.busy && outgoingCanRetry(operation),
                    onClick = {
                        retry = false
                        state.retry(operation)
                    },
                ) {
                    Text(ui(R.string.retry))
                }
            },
            dismissButton = {
                TextButton(onClick = { retry = false }) { Text(ui(R.string.cancel)) }
            },
        )
}

/** A native click survives sheet recreation while the original session joins the SDK waiter. */
private class SdkPendingChangeState(
    private val owner: SdkSessionOwner,
    private val localId: String,
) : ViewModel(owner.childScope()) {
    var busy by mutableStateOf(false)
        private set

    var failed by mutableStateOf(false)
        private set

    var completed by mutableIntStateOf(0)
        private set

    fun retry(operation: FfiOperation) {
        if (operation.id != localId || !outgoingCanRetry(operation)) return
        val decision =
            if (operation.state == FfiOperationState.UNKNOWN)
                FfiRetryDecision.ACCEPT_POSSIBLE_DUPLICATE
            else FfiRetryDecision.DEFINITE_FAILURE
        submit { it.retry(localId, decision) }
    }

    fun discard() = submit { it.discard(localId) }

    private fun submit(action: suspend (FfiOutgoing) -> Unit) {
        if (busy || owner.isRetiring) return
        busy = true
        failed = false
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            try {
                owner.session.outgoing().use { action(it) }
                completed++
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                // An error can follow a committed transition. Keep observing the original ID;
                // never enqueue or automatically repeat a change after a failed waiter.
                failed = true
            } finally {
                busy = false
            }
        }
    }
}
