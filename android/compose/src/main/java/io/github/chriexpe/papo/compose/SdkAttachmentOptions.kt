@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Shuffle
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

/**
 * Tentative native fields. SDK inspection decides which existing editor controls can be offered.
 */
@Composable
internal fun SdkAttachmentOptions(
    original: FfiOutgoingAttachment,
    onApply: (FfiOutgoingAttachment) -> Unit,
    onDismiss: () -> Unit,
    inspection: FfiAttachmentInspection? = null,
    inspectionFailed: Boolean = false,
    onEditImage: ((String, FfiAttachmentEdit, (FfiAttachmentEdit) -> Unit) -> Unit)? = null,
) {
    var name by remember(original) { mutableStateOf(original.filename) }
    var spoiler by remember(original) { mutableStateOf(original.spoiler) }
    var edit by remember(original) { mutableStateOf(original.edit) }
    var error by remember(original) { mutableStateOf(false) }
    val supported =
        inspection is FfiAttachmentInspection.Image || inspection is FfiAttachmentInspection.Media
    val anonymize =
        edit.anonymize == FfiAnonymize.REQUIRED || edit.anonymize == FfiAnonymize.WHERE_SUPPORTED
    val unsupportedRequired = !supported && edit.anonymize == FfiAnonymize.REQUIRED
    fun chooseRandom(force: Boolean = false): Boolean {
        if (!force && edit.randomName && edit.randomNameChosen) return true
        return try {
            name = randomAttachmentName(name)
            edit = edit.copy(randomName = true, randomNameChosen = true)
            error = false
            true
        } catch (_: Exception) {
            error = true
            false
        }
    }
    LaunchedEffect(supported, edit.anonymize) {
        if (supported && anonymize) chooseRandom()
    }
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
                readOnly = supported && (edit.randomName || anonymize),
                trailingIcon = {
                    if (supported && edit.randomName)
                        IconButton(onClick = { chooseRandom(force = true) }) {
                            Icon(Icons.Outlined.Shuffle, ui(R.string.attachment_random_name))
                        }
                },
            )
            ListItem(
                headlineContent = { Text(ui(R.string.attachment_spoiler)) },
                supportingContent = { Text(ui(R.string.sdk_attachment_spoiler_description)) },
                trailingContent = {
                    Switch(
                        spoiler,
                        onCheckedChange = { spoiler = it },
                        modifier = Modifier.testTag("attachment-spoiler"),
                    )
                },
            )
            if (supported) {
                ListItem(
                    headlineContent = { Text(ui(R.string.attachment_random_name)) },
                    supportingContent = {
                        if (anonymize) Text(ui(R.string.sdk_attachment_private_name))
                    },
                    trailingContent = {
                        Checkbox(
                            edit.randomName || anonymize,
                            onCheckedChange = { checked ->
                                if (checked) chooseRandom()
                                else edit = edit.copy(randomName = false, randomNameChosen = false)
                            },
                            enabled = !anonymize,
                            modifier = Modifier.testTag("attachment-random-name"),
                        )
                    },
                )
                Text(
                    ui(R.string.sdk_attachment_metadata),
                    style = MaterialTheme.typography.titleSmall,
                )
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
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            RadioButton(
                                edit.anonymize == choice,
                                onClick = {
                                    if (choice == FfiAnonymize.OFF || chooseRandom())
                                        edit = edit.copy(anonymize = choice)
                                },
                                modifier = Modifier.testTag("attachment-metadata/$choice"),
                            )
                            Text(ui(label))
                        }
                    }
            } else if (unsupportedRequired && (inspection != null || inspectionFailed)) {
                Text(
                    ui(R.string.sdk_attachment_metadata_unavailable),
                    color = MaterialTheme.colorScheme.error,
                )
                TextButton(
                    onClick = { edit = edit.copy(anonymize = FfiAnonymize.OFF) },
                    modifier = Modifier.testTag("attachment-keep-metadata"),
                ) {
                    Text(ui(R.string.sdk_attachment_keep_metadata))
                }
            } else if (inspection == null && !inspectionFailed) {
                Text(ui(R.string.loading))
            }
            if (inspectionFailed)
                Text(
                    ui(R.string.sdk_attachment_inspection_failed),
                    color = MaterialTheme.colorScheme.error,
                )
            val image = (inspection as? FfiAttachmentInspection.Image)?.info
            if (image != null && !image.animated && onEditImage != null)
                TextButton(
                    onClick = { onEditImage(name, edit) { edit = it } },
                    modifier = Modifier.testTag("attachment-edit-image"),
                ) {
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
                    enabled =
                        name.isNotBlank() &&
                            !unsupportedRequired &&
                            (!supported ||
                                !anonymize ||
                                (edit.randomName && edit.randomNameChosen)),
                    modifier = Modifier.testTag("attachment-apply"),
                ) {
                    Text(ui(R.string.attachment_apply))
                }
            }
        }
    }
}
