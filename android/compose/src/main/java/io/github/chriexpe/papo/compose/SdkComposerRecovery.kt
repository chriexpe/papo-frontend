package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

/** An uncertain admission is checked under its original local ID before Retry can exist. */
@Composable
internal fun SdkComposerRecovery(model: SdkComposerViewModel) {
    var confirmRestore by remember(model) { mutableStateOf(false) }
    model.error?.let {
        Text(
            ui(it),
            Modifier.padding(horizontal = 12.dp, vertical = 6.dp).testTag("composer-error"),
            color = MaterialTheme.colorScheme.error,
            style = MaterialTheme.typography.bodySmall,
        )
    }
    if (model.submission != null && !model.busy)
        Row {
            if (model.canRestoreSubmission) {
                TextButton(
                    onClick = {
                        if (model.editor.value.hasContent) confirmRestore = true
                        else model.restoreSubmission()
                    }
                ) {
                    Text(ui(R.string.sdk_composer_restore))
                }
                TextButton(onClick = model::discardSubmission) { Text(ui(R.string.discard)) }
            } else
                TextButton(onClick = model::reconcile) {
                    Text(ui(R.string.sdk_composer_check_send))
                }
        }
    if (confirmRestore)
        AlertDialog(
            onDismissRequest = { confirmRestore = false },
            title = { Text(ui(R.string.sdk_composer_restore)) },
            text = { Text(ui(R.string.sdk_composer_restore_confirm)) },
            confirmButton = {
                TextButton(
                    onClick = {
                        confirmRestore = false
                        model.restoreSubmission()
                    }
                ) {
                    Text(ui(R.string.sdk_composer_restore))
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmRestore = false }) { Text(ui(R.string.cancel)) }
            },
        )
}

/**
 * Only native sheet/recording presentation. No draft, source, submission or queue is stored here.
 */
internal class SdkComposerUi {
    var emojiOpen by mutableStateOf(false)
    var gifOpen by mutableStateOf(false)
    var embedsOpen by mutableStateOf(false)
    var selectedAttachment by mutableStateOf<String?>(null)
    var recording by mutableStateOf(false)
    val covered: Boolean
        get() = emojiOpen || gifOpen || embedsOpen || selectedAttachment != null
}
