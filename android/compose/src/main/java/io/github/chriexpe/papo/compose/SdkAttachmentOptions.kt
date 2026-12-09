@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Shuffle
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

/** Tentative native form values; Apply changes metadata/descriptors on the original source. */
@Composable
internal fun SdkAttachmentOptions(
    original: FfiOutgoingAttachment,
    onApply: (FfiOutgoingAttachment) -> Unit,
    onDismiss: () -> Unit,
    onEditImage: ((FfiAttachmentEdit, (FfiAttachmentEdit) -> Unit) -> Unit)? = null,
) {
    var name by remember(original) { mutableStateOf(original.filename) }
    var spoiler by remember(original) { mutableStateOf(original.spoiler) }
    var edit by remember(original) { mutableStateOf(original.edit) }
    var error by remember(original) { mutableStateOf(false) }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(ui(R.string.attachment_options), style = MaterialTheme.typography.titleLarge)
            OutlinedTextField(
                name,
                onValueChange = {
                    name = it
                    edit = edit.copy(randomName = false, randomNameChosen = false)
                },
                label = { Text(ui(R.string.attachment_filename)) },
                modifier = Modifier.fillMaxWidth().testTag("attachment-filename"),
                singleLine = true,
                trailingIcon = {
                    IconButton(
                        onClick = {
                            try {
                                name = randomAttachmentName(name)
                                edit = edit.copy(randomName = true, randomNameChosen = true)
                                error = false
                            } catch (_: Exception) {
                                error = true
                            }
                        }
                    ) {
                        Icon(Icons.Outlined.Shuffle, ui(R.string.attachment_random_name))
                    }
                },
            )
            ListItem(
                headlineContent = { Text(ui(R.string.attachment_spoiler)) },
                supportingContent = { Text(ui(R.string.sdk_attachment_spoiler_description)) },
                trailingContent = { Switch(spoiler, onCheckedChange = { spoiler = it }) },
            )
            Text(ui(R.string.sdk_attachment_metadata), style = MaterialTheme.typography.titleSmall)
            Text(
                ui(R.string.sdk_attachment_metadata_description),
                style = MaterialTheme.typography.bodySmall,
            )
            listOf(
                    FfiAnonymize.OFF to R.string.sdk_attachment_metadata_off,
                    FfiAnonymize.WHERE_SUPPORTED to R.string.sdk_attachment_metadata_supported,
                    FfiAnonymize.REQUIRED to R.string.sdk_attachment_metadata_required,
                )
                .forEach { (choice, label) ->
                    Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                        RadioButton(
                            edit.anonymize == choice,
                            onClick = { edit = edit.copy(anonymize = choice) },
                        )
                        Text(ui(label))
                    }
                }
            if (onEditImage != null)
                TextButton(onClick = { onEditImage(edit) { edit = it } }) {
                    Text(ui(R.string.edit_image))
                }
            if (error)
                Text(
                    ui(R.string.attachment_options_failed),
                    color = MaterialTheme.colorScheme.error,
                )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(onClick = onDismiss) { Text(ui(R.string.cancel)) }
                Button(
                    onClick = {
                        onApply(original.copy(filename = name, spoiler = spoiler, edit = edit))
                    },
                    enabled = name.isNotBlank(),
                ) {
                    Text(ui(R.string.attachment_apply))
                }
            }
        }
    }
}
