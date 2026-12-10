@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** One timeline-owned local echo. Recovery commands use its original operation ID. */
@Composable
internal fun SdkOutgoingMessage(
    owner: SdkSessionOwner,
    item: FfiTimelineItem.LocalEcho,
    members: List<FfiMemberItem>,
    progress: FfiUploadProgress?,
    onProfile: (String) -> Unit,
    onExternal: (FfiExternalAuthor, FfiAvatarOwner?) -> Unit,
    onSticker: (String) -> Unit,
    onJump: (FfiTimelineOpen) -> Unit,
    observeSource: suspend (FfiMessage) -> FfiSourceMessageSubscription,
    onCovered: (Boolean) -> Unit,
) {
    val session = owner.session
    val operation = item.operation
    val scope = rememberSdkSurfaceScope(owner)
    val clipboard = LocalClipboardManager.current
    var busy by remember(session, operation.id) { mutableStateOf(false) }
    var failed by remember(session, operation.id) { mutableStateOf(false) }
    var menu by remember(session, operation.id) { mutableStateOf(false) }
    var confirmRetry by remember(session, operation.id) { mutableStateOf(false) }
    SideEffect { onCovered(menu || confirmRetry) }
    DisposableEffect(session, operation.id) { onDispose { onCovered(false) } }
    fun command(action: suspend (FfiOutgoing) -> Unit) {
        if (busy) return
        busy = true
        failed = false
        scope.launch {
            try {
                session.outgoing().use { action(it) }
                menu = false
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                failed = true
                menu = true
            } finally {
                busy = false
            }
        }
    }
    SdkOutgoingRow(
        session,
        item,
        members,
        onProfile,
        onExternal,
        onSticker,
        onJump,
        observeSource,
        onActions = { menu = true },
    ) {
        Text(
            ui(outgoingStatusLabel(operation.state)),
            style = MaterialTheme.typography.labelSmall,
            color =
                if (operation.state in setOf(FfiOperationState.FAILED, FfiOperationState.UNKNOWN))
                    MaterialTheme.colorScheme.error
                else MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.testTag("outgoing-state"),
        )
        if (
            operation.state == FfiOperationState.SENDING &&
                progress?.operationId == operation.id &&
                progress.totalBytes > 0uL
        ) {
            val fraction =
                (progress.bytesUploaded.toDouble() / progress.totalBytes.toDouble())
                    .toFloat()
                    .coerceIn(0f, 1f)
            LinearProgressIndicator(
                progress = { fraction },
                Modifier.fillMaxWidth().testTag("outgoing-upload-progress"),
            )
        }
    }
    if (menu)
        ModalBottomSheet(onDismissRequest = { menu = false }) {
            Column(
                Modifier.navigationBarsPadding()
                    .heightIn(max = 640.dp)
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 16.dp)
            ) {
                val content =
                    (operation.kind as? FfiOperationKind.Message)?.message?.content.orEmpty()
                Text(
                    content,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier =
                        Modifier.padding(horizontal = 16.dp, vertical = 12.dp)
                            .testTag("message-actions-preview"),
                )
                SheetAction(ui(R.string.copy_text), Icons.Outlined.ContentCopy) {
                    clipboard.setText(AnnotatedString(content))
                    menu = false
                }
                outgoingFailureLabel(operation.failure)?.let {
                    Text(
                        ui(it),
                        Modifier.padding(16.dp),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                }
                if (outgoingCanRetry(operation))
                    SheetAction(ui(R.string.retry_sending), Icons.Outlined.Refresh) {
                        if (!busy) {
                            menu = false
                            confirmRetry = true
                        }
                    }
                if (
                    operation.state in
                        setOf(
                            FfiOperationState.PREPARING,
                            FfiOperationState.QUEUED,
                            FfiOperationState.SENDING,
                        ) &&
                        !(operation.kind as? FfiOperationKind.Message)
                            ?.message
                            ?.attachments
                            .isNullOrEmpty()
                )
                    SheetAction(ui(R.string.sdk_cancel_upload), Icons.Outlined.Close) {
                        command { it.cancelUpload(operation.id) }
                    }
                if (
                    operation.state != FfiOperationState.SENDING &&
                        operation.state != FfiOperationState.UNSUPPORTED
                )
                    SheetAction(
                        ui(
                            if (operation.state == FfiOperationState.SENT)
                                R.string.sdk_outgoing_dismiss_receipt
                            else R.string.discard_unsent_message
                        ),
                        Icons.Outlined.DeleteOutline,
                    ) {
                        command { it.discard(operation.id) }
                    }
                if (failed)
                    Text(
                        ui(R.string.sdk_outgoing_action_failed),
                        Modifier.padding(16.dp),
                        color = MaterialTheme.colorScheme.error,
                    )
                if (busy)
                    CircularProgressIndicator(
                        Modifier.padding(16.dp).size(18.dp),
                        strokeWidth = 2.dp,
                    )
                Spacer(Modifier.height(16.dp))
            }
        }
    if (confirmRetry)
        AlertDialog(
            onDismissRequest = { confirmRetry = false },
            title = { Text(ui(R.string.retry_sending_2)) },
            text = {
                Text(
                    ui(
                        if (operation.state == FfiOperationState.UNKNOWN)
                            R.string.message_retry_confirmation
                        else R.string.try_sending_this_message_again
                    )
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        confirmRetry = false
                        command {
                            it.retry(
                                operation.id,
                                if (operation.state == FfiOperationState.UNKNOWN)
                                    FfiRetryDecision.ACCEPT_POSSIBLE_DUPLICATE
                                else FfiRetryDecision.DEFINITE_FAILURE,
                            )
                        }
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
