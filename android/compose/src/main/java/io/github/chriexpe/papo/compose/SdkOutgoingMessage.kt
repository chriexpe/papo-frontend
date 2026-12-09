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

/**
 * Renders the conversation window's immutable local echo; no second outbox observation or queue.
 */
@Composable
internal fun SdkOutgoingMessage(
    session: FfiSession,
    operation: FfiOperation,
    progress: FfiUploadProgress? = null,
    content: @Composable () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var busy by remember(session, operation.id) { mutableStateOf(false) }
    var failed by remember(session, operation.id) { mutableStateOf(false) }
    fun command(action: suspend (FfiOutgoing) -> Unit) {
        if (busy) return
        busy = true
        failed = false
        scope.launch {
            try {
                session.outgoing().use { action(it) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                failed = true
            } finally {
                busy = false
            }
        }
    }
    OutgoingMessageStatus(
        operation,
        progress,
        busy,
        onRetry = { decision -> command { it.retry(operation.id, decision) } },
        onDiscard = { command { it.discard(operation.id) } },
        onCancelUpload = { command { it.cancelUpload(operation.id) } },
    ) {
        content()
        if (failed)
            Text(
                ui(R.string.sdk_outgoing_action_failed),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
    }
}

/** These labels/actions present shared facts; every command is still validated by the SDK. */
@Composable
internal fun OutgoingMessageStatus(
    operation: FfiOperation,
    progress: FfiUploadProgress?,
    busy: Boolean,
    onRetry: (FfiRetryDecision) -> Unit,
    onDiscard: () -> Unit,
    onCancelUpload: () -> Unit,
    content: @Composable () -> Unit,
) {
    var confirmRetry by remember(operation.id) { mutableStateOf(false) }
    val state = operation.state
    val message = (operation.kind as? FfiOperationKind.Message)?.message
    Column(
        Modifier.fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 6.dp)
            .testTag("outgoing/${operation.id}")
    ) {
        content()
        Text(
            ui(outgoingStatusLabel(state)),
            style = MaterialTheme.typography.labelSmall,
            color =
                if (state == FfiOperationState.FAILED || state == FfiOperationState.UNKNOWN)
                    MaterialTheme.colorScheme.error
                else MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.testTag("outgoing-state"),
        )
        outgoingFailureLabel(operation.failure)?.let {
            Text(ui(it), style = MaterialTheme.typography.bodySmall)
        }
        if (
            state == FfiOperationState.SENDING &&
                progress?.operationId == operation.id &&
                progress.totalBytes > 0uL
        ) {
            val fraction =
                (progress.bytesUploaded.toDouble() / progress.totalBytes.toDouble())
                    .toFloat()
                    .coerceIn(0f, 1f)
            LinearProgressIndicator(
                progress = { fraction },
                modifier = Modifier.fillMaxWidth().testTag("outgoing-upload-progress"),
            )
            Text(
                ui(R.string.sdk_outgoing_upload_progress, (fraction * 100).toInt()),
                style = MaterialTheme.typography.labelSmall,
            )
        }
        Row {
            if (outgoingCanRetry(operation))
                TextButton(
                    onClick = {
                        if (state == FfiOperationState.UNKNOWN) confirmRetry = true
                        else onRetry(FfiRetryDecision.DEFINITE_FAILURE)
                    },
                    enabled = !busy,
                ) {
                    Text(ui(R.string.retry_sending))
                }
            if (
                !message?.attachments.isNullOrEmpty() &&
                    state in
                        setOf(
                            FfiOperationState.PREPARING,
                            FfiOperationState.QUEUED,
                            FfiOperationState.SENDING,
                        )
            ) {
                TextButton(onClick = onCancelUpload, enabled = !busy) {
                    Text(ui(R.string.sdk_cancel_upload))
                }
            }
            if (state != FfiOperationState.SENDING && state != FfiOperationState.UNSUPPORTED)
                TextButton(onClick = onDiscard, enabled = !busy) {
                    Text(
                        ui(
                            if (state == FfiOperationState.SENT)
                                R.string.sdk_outgoing_dismiss_receipt
                            else R.string.discard_unsent_message
                        )
                    )
                }
            if (busy)
                CircularProgressIndicator(Modifier.size(18.dp).padding(2.dp), strokeWidth = 2.dp)
        }
    }
    if (confirmRetry)
        AlertDialog(
            onDismissRequest = { confirmRetry = false },
            title = { Text(ui(R.string.retry_sending_2)) },
            text = { Text(ui(R.string.message_retry_confirmation)) },
            confirmButton = {
                TextButton(
                    onClick = {
                        confirmRetry = false
                        onRetry(FfiRetryDecision.ACCEPT_POSSIBLE_DUPLICATE)
                    },
                    enabled = !busy,
                ) {
                    Text(ui(R.string.send_again))
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmRetry = false }) { Text(ui(R.string.cancel)) }
            },
        )
}

internal fun outgoingCanRetry(operation: FfiOperation): Boolean =
    operation.kind !is FfiOperationKind.Reaction &&
        operation.state in setOf(FfiOperationState.FAILED, FfiOperationState.UNKNOWN) &&
        operation.failure !in
            setOf(
                FfiOperationFailure.Dependency,
                FfiOperationFailure.AttachmentLost,
                FfiOperationFailure.AttachmentRefused,
                FfiOperationFailure.Unsupported,
            )

private fun outgoingStatusLabel(state: FfiOperationState): Int =
    when (state) {
        FfiOperationState.PREPARING -> R.string.preparing_attachments
        FfiOperationState.QUEUED -> R.string.queued_saved_on_this_device
        FfiOperationState.SENDING -> R.string.sending
        FfiOperationState.SENT -> R.string.sdk_outgoing_sent
        FfiOperationState.FAILED -> R.string.sdk_outgoing_failed
        FfiOperationState.UNKNOWN -> R.string.sdk_outgoing_unknown
        FfiOperationState.UNSUPPORTED -> R.string.sdk_outgoing_unsupported
    }

private fun outgoingFailureLabel(failure: FfiOperationFailure?): Int? =
    when (failure) {
        FfiOperationFailure.AttachmentLost -> R.string.sdk_outgoing_attachment_lost
        FfiOperationFailure.AttachmentRefused -> R.string.sdk_outgoing_attachment_refused
        FfiOperationFailure.Dependency -> R.string.sdk_outgoing_dependency_failed
        FfiOperationFailure.Cancelled -> R.string.sdk_outgoing_cancelled
        FfiOperationFailure.Unsupported -> R.string.sdk_outgoing_unsupported
        is FfiOperationFailure.Rejected -> R.string.sdk_outgoing_rejected
        null -> null
    }
