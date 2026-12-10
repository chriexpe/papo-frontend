@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Original options form with tentative descriptors; Apply leaves byte preparation with the SDK. */
@Composable
internal fun SdkAttachmentOptions(
    session: FfiSession,
    original: FfiOutgoingAttachment,
    onApply: (FfiOutgoingAttachment) -> Unit,
    onDismiss: () -> Unit,
) {
    val owner = requireSdkMediaOwner(session)
    val scope = rememberSdkSurfaceScope(owner)
    val staged = rememberAttachmentPreview(original.payload)
    var inspection by remember(staged) { mutableStateOf<FfiAttachmentInspection?>(null) }
    var inspecting by remember(staged) { mutableStateOf(staged != null) }
    var error by remember(original) { mutableStateOf("") }
    var stem by remember(original) { mutableStateOf(attachmentStem(original.filename)) }
    var spoiler by remember(original) { mutableStateOf(original.spoiler) }
    var edit by remember(original) { mutableStateOf(original.edit) }
    var editing by remember(original) { mutableStateOf(false) }
    var extension by remember(original) { mutableStateOf(attachmentExtension(original.filename)) }
    val filename = stem + if (extension.isEmpty()) "" else ".$extension"
    val image = (inspection as? FfiAttachmentInspection.Image)?.info
    val removeMetadata = edit.anonymize != FfiAnonymize.OFF
    val supported =
        inspection is FfiAttachmentInspection.Image || inspection is FfiAttachmentInspection.Media
    val size = remember(staged) { staged?.let { runCatching { it.sizeBytes() }.getOrNull() } }
    fun randomName(): Boolean =
        try {
            val chosen = randomAttachmentName(stem + if (extension.isEmpty()) "" else ".$extension")
            stem = attachmentStem(chosen)
            extension = attachmentExtension(chosen)
            edit = edit.copy(randomName = true, randomNameChosen = true)
            error = ""
            true
        } catch (_: Exception) {
            error = ui(R.string.attachment_options_failed)
            false
        }
    DisposableEffect(scope, staged) {
        val job = scope.launch {
            if (staged == null) return@launch
            try {
                val result = session.inspectAttachment(staged)
                inspection =
                    if (result is FfiAttachmentInspection.Media) {
                        result.info.trimming?.close()
                        FfiAttachmentInspection.Media(result.info.copy(trimming = null))
                    } else result
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = ui(R.string.sdk_attachment_inspection_failed)
            } finally {
                inspecting = false
            }
        }
        onDispose { job.cancel() }
    }
    if (editing && image != null && staged != null) {
        NativeImageEditor(
            source = remember(owner, staged) { sdkMediaImage(SdkMediaInput.Staged(owner, staged)) },
            filename = filename,
            sourceWidth = image.width.toInt(),
            sourceHeight = image.height.toInt(),
            purpose = ImageEditPurpose.Attachment,
            onDismiss = { editing = false },
            onApply = { crop, _ ->
                edit = edit.copy(crop = crop)
                editing = false
            },
            initialCrop = edit.crop,
            quarterTurns = edit.quarterTurns.toInt(),
            sourceFormat = image.format.name,
            sourceBytes = size,
        )
        return
    }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        Column(
            Modifier.fillMaxWidth()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 20.dp)
                .testTag("attachment-options"),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(ui(R.string.attachment_options), style = MaterialTheme.typography.titleLarge)
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Box(
                    Modifier.size(76.dp)
                        .clip(RoundedCornerShape(12.dp))
                        .background(MaterialTheme.colorScheme.surfaceContainerHigh),
                    contentAlignment = Alignment.Center,
                ) {
                    if (spoiler) Icon(Icons.Outlined.VisibilityOff, ui(R.string.attachment_spoiler))
                    else if (staged != null)
                        SdkAttachmentThumbnail(
                            owner,
                            staged,
                            original.copy(filename = filename, edit = edit),
                            Modifier.fillMaxSize(),
                        )
                    else if (inspecting)
                        CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                    else Icon(Icons.Outlined.InsertDriveFile, null)
                }
                Column(Modifier.weight(1f)) {
                    Text(
                        filename,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Text(
                        size
                            ?.let {
                                attachmentSize(it.coerceAtMost(Long.MAX_VALUE.toULong()).toLong())
                            }
                            .orEmpty(),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            OutlinedTextField(
                value = stem,
                onValueChange = {
                    stem = it
                    edit = edit.copy(randomName = false, randomNameChosen = false)
                    error = ""
                },
                readOnly = removeMetadata,
                label = { Text(ui(R.string.attachment_filename)) },
                suffix = if (extension.isNotEmpty()) ({ Text(".$extension") }) else null,
                trailingIcon = {
                    IconButton(onClick = { randomName() }) {
                        Icon(Icons.Outlined.Shuffle, ui(R.string.attachment_random_name))
                    }
                },
                singleLine = true,
                modifier = Modifier.fillMaxWidth().testTag("attachment-filename"),
            )
            AttachmentOptionToggle(
                ui(R.string.attachment_spoiler),
                ui(R.string.attachment_spoiler_description),
                spoiler,
                true,
                "attachment-spoiler",
            ) {
                spoiler = it
            }
            if (supported || removeMetadata) {
                AttachmentOptionToggle(
                    ui(R.string.attachment_remove_metadata),
                    ui(R.string.attachment_metadata_description),
                    removeMetadata,
                    !inspecting,
                    "attachment-metadata",
                ) { checked ->
                    if (!checked) edit = edit.copy(anonymize = FfiAnonymize.OFF)
                    else if (supported && randomName())
                        edit = edit.copy(anonymize = FfiAnonymize.REQUIRED)
                }
                if (removeMetadata)
                    Text(
                        ui(R.string.sdk_attachment_private_name),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
            }
            if (image != null) {
                OutlinedButton(
                    enabled = !image.animated,
                    modifier = Modifier.fillMaxWidth().testTag("attachment-edit-image"),
                    onClick = { editing = true },
                ) {
                    Icon(Icons.Outlined.Crop, null, Modifier.size(20.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(ui(R.string.edit_image))
                }
                Text(
                    ui(
                        if (image.animated) R.string.sdk_image_animation_original
                        else R.string.attachment_reencode_description
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (error.isNotEmpty())
                Text(
                    error,
                    color = MaterialTheme.colorScheme.error,
                    style = MaterialTheme.typography.bodySmall,
                )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedButton(onClick = onDismiss, modifier = Modifier.weight(1f)) {
                    Text(ui(R.string.cancel))
                }
                Button(
                    enabled = !inspecting && !owner.isRetiring,
                    modifier = Modifier.weight(1f).testTag("apply-attachment-options"),
                    onClick = {
                        if (!removeMetadata || edit.randomNameChosen || randomName())
                            onApply(
                                original.copy(
                                    filename =
                                        stem + if (extension.isEmpty()) "" else ".$extension",
                                    spoiler = spoiler,
                                    edit = edit,
                                )
                            )
                    },
                ) {
                    Text(ui(R.string.attachment_apply))
                }
            }
        }
    }
}
