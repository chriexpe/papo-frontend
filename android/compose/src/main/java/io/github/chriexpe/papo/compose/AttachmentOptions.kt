@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import com.papo.sdk.generated.FfiAnonymize
import com.papo.sdk.generated.randomAttachmentName
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * A file's options before sending: its name (or a random one the SDK draws), Spoiler, and Remove
 * metadata, which asks the SDK to send only what shows the picture or plays the sound, and for a
 * still picture Edit image, its framing. The bytes stay staged as they are; the SDK applies the
 * choices when the message is sent.
 */
@Composable
internal fun AttachmentOptions(
    tile: ComposerTile,
    onApply: (ComposerTile) -> Unit,
    onDismiss: () -> Unit,
) {
    val extension = attachmentExtension(tile.filename)
    var stem by rememberSaveable(tile.key) { mutableStateOf(attachmentStem(tile.filename)) }
    var spoiler by rememberSaveable(tile.key) { mutableStateOf(tile.spoiler) }
    var removeMetadata by rememberSaveable(tile.key) { mutableStateOf(tile.anonymized) }
    // A name drawn here is the SDK's random shape, so cleaning keeps it rather than draw another.
    var drawn by rememberSaveable(tile.key) { mutableStateOf(tile.edit.randomNameChosen) }
    var error by remember { mutableStateOf("") }
    // Framing is a choice like the others: it reaches the tile only with Apply.
    var crop by remember(tile.key) { mutableStateOf(tile.edit.crop) }
    var editing by remember { mutableStateOf<EditorPicture?>(null) }
    val coroutines = rememberCoroutineScope()
    val filename = stem + if (extension.isEmpty()) "" else ".$extension"
    val valid = validAttachmentName(stem) && validAttachmentName(filename)
    // Only a file the SDK found it can clean offers cleaning; any other would be refused at Send.
    val canStrip = tile.inspection == TileInspection.Cleanable
    val framed = tile.copy(edit = tile.edit.copy(crop = crop))
    editing?.let { picture ->
        ImageEditor(picture, ImageUse.Attachment, crop, onDismiss = { editing = null }) {
            crop = it
        }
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
                AttachmentThumbnail(framed, spoiler, Modifier.size(76.dp))
                Column(Modifier.weight(1f)) {
                    Text(
                        filename,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.titleSmall,
                    )
                    if (tile.sizeBytes >= 0)
                        Text(
                            attachmentSize(tile.sizeBytes),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                }
            }
            OutlinedTextField(
                value = stem,
                onValueChange = {
                    stem = it
                    drawn = false
                    error = ""
                },
                label = { Text(ui(R.string.attachment_filename)) },
                suffix = if (extension.isNotEmpty()) ({ Text(".$extension") }) else null,
                trailingIcon = {
                    IconButton(
                        onClick = {
                            runCatching { randomAttachmentName(tile.filename) }
                                .onSuccess {
                                    stem = attachmentStem(it)
                                    drawn = true
                                }
                        }
                    ) {
                        Icon(Icons.Outlined.Shuffle, ui(R.string.attachment_random_name))
                    }
                },
                singleLine = true,
                isError = !valid,
                supportingText =
                    if (!valid) ({ Text(ui(R.string.attachment_filename_invalid)) }) else null,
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
            if (canStrip)
                AttachmentOptionToggle(
                    ui(R.string.attachment_remove_metadata),
                    ui(R.string.attachment_metadata_description),
                    removeMetadata,
                    true,
                    "attachment-metadata",
                ) {
                    removeMetadata = it
                }
            if (canStrip && removeMetadata)
                Text(
                    ui(R.string.attachment_cleaned_random_name),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            val facts = tile.picture
            val preview = tile.preview
            if (tile.editable && facts != null && preview != null) {
                OutlinedButton(
                    modifier = Modifier.fillMaxWidth().testTag("attachment-edit-image"),
                    onClick = {
                        error = ""
                        coroutines.launch {
                            try {
                                val staged = tile.staged() ?: error("not staged")
                                editing =
                                    EditorPicture(
                                        staged,
                                        preview,
                                        tile.filename,
                                        facts.width,
                                        facts.height,
                                    )
                            } catch (cancellation: CancellationException) {
                                throw cancellation
                            } catch (_: Exception) {
                                error = ui(R.string.couldn_t_edit_this_image)
                            }
                        }
                    },
                ) {
                    Icon(Icons.Outlined.Crop, null, Modifier.size(20.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(ui(R.string.edit_image))
                }
                Text(
                    ui(R.string.attachment_reencode_description),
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
                    enabled = valid,
                    modifier = Modifier.weight(1f).testTag("apply-attachment-options"),
                    onClick = {
                        onApply(
                            tile.copy(
                                filename = filename,
                                spoiler = spoiler,
                                edit =
                                    tile.edit.copy(
                                        anonymize =
                                            if (removeMetadata) FfiAnonymize.WHERE_SUPPORTED
                                            else FfiAnonymize.OFF,
                                        randomNameChosen = drawn,
                                        quarterTurns = 0u,
                                        crop = crop,
                                    ),
                            )
                        )
                        onDismiss()
                    },
                ) {
                    Text(ui(R.string.attachment_apply))
                }
            }
        }
    }
}

@Composable
private fun AttachmentOptionToggle(
    title: String,
    description: String,
    checked: Boolean,
    enabled: Boolean,
    tag: String,
    onChange: (Boolean) -> Unit,
) {
    Row(
        Modifier.fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .clickable(enabled = enabled, role = Role.Switch) { onChange(!checked) }
            .padding(14.dp)
            .testTag(tag),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(
                description,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(checked = checked, onCheckedChange = onChange, enabled = enabled)
    }
}

internal fun attachmentSize(bytes: Long): String =
    if (bytes >= 1024 * 1024) "${bytes / (1024 * 1024)} MB"
    else "${(bytes / 1024).coerceAtLeast(1)} KB"

/**
 * Shared thumbnail treatment for the pending strip and its options sheet: a picture as it will go,
 * its framing applied.
 */
@Composable
internal fun AttachmentThumbnail(
    tile: ComposerTile,
    spoiler: Boolean,
    modifier: Modifier = Modifier,
) {
    val preview = tile.preview
    val mime = tile.mime
    val crop = tile.shownCrop
    val facts = tile.picture
    Box(
        modifier
            .clip(RoundedCornerShape(12.dp))
            .background(MaterialTheme.colorScheme.surfaceContainerHigh),
        contentAlignment = Alignment.Center,
    ) {
        if (spoiler) Icon(Icons.Outlined.VisibilityOff, ui(R.string.attachment_spoiler))
        else if (preview != null && crop != null && facts != null)
            CroppedPicture(
                preview,
                crop,
                Modifier.fillMaxSize(),
                pictureAspect = facts.width.toFloat() / facts.height,
            )
        else if (mime.startsWith("image/") && preview != null)
            AsyncImage(
                preview,
                null,
                imageLoader = MediaImages.loader(LocalContext.current),
                modifier = Modifier.fillMaxSize(),
                contentScale = ContentScale.Crop,
            )
        else
            Icon(
                if (mime.startsWith("audio/")) Icons.Outlined.Mic
                else if (mime.startsWith("video/")) Icons.Outlined.Videocam
                else Icons.Outlined.InsertDriveFile,
                null,
            )
    }
}
