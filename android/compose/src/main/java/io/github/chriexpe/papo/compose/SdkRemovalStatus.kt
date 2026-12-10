package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * Renders the SDK's retained cleanup job. Only an explicit tap retries an uncertain remote write.
 */
@Composable
internal fun SdkRemovalStatus(client: FfiClient, job: FfiRemovalJob) {
    var expanded by remember(job.id) { mutableStateOf(false) }
    var confirmLocal by remember(job.id) { mutableStateOf(false) }
    var busy by remember(job.id) { mutableStateOf(false) }
    var error by remember(job.id) { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    val remote = job.step == FfiRemovalStep.REMOTE_PUSH
    val unresolved =
        job.push == FfiPushCleanupStatus.PENDING || job.push == FfiPushCleanupStatus.UNKNOWN
    val title =
        ui(
            if (job.mode == FfiRemovalMode.SIGN_OUT) R.string.sdk_sign_out_cleanup
            else R.string.sdk_removal_cleanup
        )
    val status = sdkRemovalDescription(job)
    fun run(action: suspend () -> Unit) {
        if (busy) return
        busy = true
        error = ""
        scope.launch {
            try {
                action()
                confirmLocal = false
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                error = accountFailureMessage(failure)
            } finally {
                busy = false
            }
        }
    }
    DensityListItem(
        headlineContent = { Text(title) },
        supportingContent = { Text(status) },
        leadingContent = { Icon(Icons.Outlined.DeleteOutline, null) },
        trailingContent = { Icon(Icons.Outlined.ChevronRight, null) },
        modifier = Modifier.clip(RoundedCornerShape(22.dp)).clickable { expanded = true },
    )
    if (expanded)
        AlertDialog(
            onDismissRequest = { if (!busy) expanded = false },
            title = { Text(title) },
            text = {
                Column {
                    Text(status)
                    if (error.isNotBlank()) Text(error, color = MaterialTheme.colorScheme.error)
                    if (remote && unresolved)
                        TextButton(enabled = !busy, onClick = { confirmLocal = true }) {
                            Text(ui(R.string.sdk_forget_locally))
                        }
                }
            },
            confirmButton = {
                if (remote && unresolved)
                    TextButton(
                        enabled = !busy,
                        onClick = { run { client.retryPushCleanup(job.id) } },
                    ) {
                        Text(ui(R.string.sdk_retry_remote_cleanup))
                    }
                else if (!remote && job.step != FfiRemovalStep.UNSUPPORTED)
                    TextButton(enabled = !busy, onClick = { run { client.retryRemovals() } }) {
                        Text(ui(R.string.sdk_retry_local_cleanup))
                    }
            },
            dismissButton = {
                TextButton(enabled = !busy, onClick = { expanded = false }) {
                    Text(ui(R.string.close))
                }
            },
        )
    if (confirmLocal)
        AlertDialog(
            onDismissRequest = { if (!busy) confirmLocal = false },
            title = { Text(ui(R.string.sdk_forget_locally)) },
            text = { Text(ui(R.string.sdk_forget_locally_description)) },
            confirmButton = {
                TextButton(
                    enabled = !busy,
                    onClick = { run { client.forgetRemovalLocally(job.id) } },
                ) {
                    Text(ui(R.string.sdk_forget_locally), color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = {
                TextButton(enabled = !busy, onClick = { confirmLocal = false }) {
                    Text(ui(R.string.cancel))
                }
            },
        )
}

/** No local UI completion or a later retry erases the SDK's original Unknown evidence. */
internal fun sdkRemovalDescription(job: FfiRemovalJob): String =
    when {
        job.step == FfiRemovalStep.UNSUPPORTED || job.push == FfiPushCleanupStatus.UNSUPPORTED ->
            ui(R.string.sdk_account_unsupported)
        job.step != FfiRemovalStep.REMOTE_PUSH -> ui(R.string.server_cleanup_pending)
        job.push == FfiPushCleanupStatus.UNKNOWN -> ui(R.string.sdk_remote_cleanup_unknown)
        job.push == FfiPushCleanupStatus.PENDING -> ui(R.string.sdk_remote_cleanup_pending)
        job.push == FfiPushCleanupStatus.LOCALLY_FORGOTTEN ->
            ui(R.string.sdk_remote_cleanup_forgotten)
        job.push == FfiPushCleanupStatus.REMOVED -> ui(R.string.sdk_remote_cleanup_removed)
        else -> ui(R.string.sdk_remote_cleanup_untracked)
    }
