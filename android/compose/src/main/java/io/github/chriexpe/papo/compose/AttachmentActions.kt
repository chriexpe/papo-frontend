@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AttachFile
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Mic
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.PhotoLibrary
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The composer's attach button: a press opens the photo picker; a long press shows Choose files and
 * Camera above it, as before. Picked files go to the composer's tray.
 */
@Composable
internal fun AttachmentActions(
    composer: ConversationComposer,
    enabled: Boolean,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val coroutines = rememberCoroutineScope()
    var expanded by remember(composer) { mutableStateOf(false) }
    var cameraPath by rememberSaveable { mutableStateOf("") }
    var cameraName by rememberSaveable { mutableStateOf("") }
    fun keep(uris: List<Uri>) {
        uris.forEach { uri ->
            runCatching {
                context.contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            }
        }
        composer.attach(context, uris)
    }
    val gallery =
        rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(10)) {
            keep(it)
        }
    val files =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) {
            keep(it)
        }
    val camera =
        rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { accepted ->
            val path = cameraPath
            cameraPath = ""
            if (path.isEmpty()) return@rememberLauncherForActivityResult
            val file = File(path)
            if (accepted)
                composer.attach(
                    context,
                    listOf(
                        FileProvider.getUriForFile(context, "${context.packageName}.files", file)
                    ),
                    name = cameraName,
                    afterCopy = { file.delete() },
                )
            else file.delete()
        }
    val microphone =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
            if (allowed) composer.recorder.start()
            else composer.note(ui(R.string.microphone_permission_description))
        }
    BackHandler(expanded) { expanded = false }
    Box(modifier.size(LocalUiDimensions.current.attachmentSize)) {
        Column(
            Modifier.align(Alignment.BottomStart)
                .offset(y = (-72).dp)
                .wrapContentSize(Alignment.BottomStart, unbounded = true)
        ) {
            AnimatedVisibility(
                expanded && enabled,
                enter = expandVertically(expandFrom = Alignment.Bottom) + fadeIn(),
                exit = shrinkVertically(shrinkTowards = Alignment.Bottom) + fadeOut(),
            ) {
                Column(
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                    modifier = Modifier.width(184.dp),
                ) {
                    AttachmentAction(ui(R.string.record_audio), Icons.Outlined.Mic) {
                        expanded = false
                        val granted =
                            context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) ==
                                PackageManager.PERMISSION_GRANTED
                        if (granted) composer.recorder.start()
                        else microphone.launch(Manifest.permission.RECORD_AUDIO)
                    }
                    AttachmentAction(ui(R.string.choose_files), Icons.Outlined.AttachFile) {
                        expanded = false
                        runCatching { files.launch(arrayOf("*/*")) }
                            .onFailure {
                                composer.note(
                                    ui(R.string.no_file_picker_is_available_on_this_device)
                                )
                            }
                    }
                    AttachmentAction("Camera", Icons.Outlined.PhotoCamera) {
                        expanded = false
                        coroutines.launch {
                            val file =
                                withContext(Dispatchers.IO) {
                                    File(context.cacheDir, "captures")
                                        .apply { mkdirs() }
                                        .let { File.createTempFile("photo-", ".jpg", it) }
                                }
                            cameraPath = file.absolutePath
                            cameraName = captureName("Photo", "jpg")
                            try {
                                camera.launch(
                                    FileProvider.getUriForFile(
                                        context,
                                        "${context.packageName}.files",
                                        file,
                                    )
                                )
                            } catch (_: Exception) {
                                file.delete()
                                cameraPath = ""
                                composer.note(
                                    ui(R.string.no_camera_app_is_available_on_this_device)
                                )
                            }
                        }
                    }
                }
            }
        }
        GlassPill(Modifier.fillMaxSize(), radius = 20) {
            Box(
                Modifier.fillMaxSize()
                    .clip(RoundedCornerShape(20.dp))
                    .combinedClickable(
                        enabled = enabled,
                        role = Role.Button,
                        onClickLabel = ui(R.string.open_gallery),
                        onLongClickLabel = ui(R.string.more_attachment_options),
                        onClick = {
                            expanded = false
                            runCatching {
                                gallery.launch(
                                    PickVisualMediaRequest(
                                        ActivityResultContracts.PickVisualMedia.ImageAndVideo
                                    )
                                )
                            }
                        },
                        onLongClick = { expanded = !expanded },
                    )
                    .semantics {
                        contentDescription = ui(R.string.open_gallery)
                        stateDescription =
                            if (expanded) ui(R.string.expanded) else ui(R.string.collapsed)
                    },
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    Icons.Outlined.PhotoLibrary,
                    null,
                    tint =
                        MaterialTheme.colorScheme.onSurface.copy(alpha = if (enabled) 1f else .38f),
                )
            }
        }
    }
}

@Composable
private fun AttachmentAction(label: String, icon: ImageVector, onClick: () -> Unit) {
    GlassPill(Modifier.fillMaxWidth(), radius = 20) {
        TextButton(
            onClick = onClick,
            modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp),
            contentPadding = PaddingValues(horizontal = 16.dp),
        ) {
            Icon(icon, null, Modifier.size(24.dp))
            Spacer(Modifier.width(12.dp))
            Text(label, Modifier.weight(1f))
        }
    }
}

/** The tray: one tile per file, in order; a tile opens its options, its ✕ removes it. */
@Composable
internal fun PendingAttachments(
    tiles: List<ComposerTile>,
    enabled: Boolean,
    edit: (ComposerTile) -> Unit,
    remove: (ComposerTile) -> Unit,
) {
    if (tiles.isEmpty()) return
    Row(
        Modifier.fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        tiles.forEach { tile ->
            PendingAttachmentTile(tile, enabled, edit = { edit(tile) }, remove = { remove(tile) })
        }
    }
}

/** Compact tiles leave room for several files; the thumbnail opens the options sheet. */
@Composable
private fun PendingAttachmentTile(
    tile: ComposerTile,
    enabled: Boolean,
    edit: () -> Unit,
    remove: () -> Unit,
) {
    Column(
        Modifier.width(104.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .clickable(enabled = enabled, role = Role.Button, onClick = edit)
            .semantics { contentDescription = ui(R.string.attachment_options_named, tile.filename) }
            .padding(6.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Box(Modifier.fillMaxWidth().height(72.dp)) {
            AttachmentThumbnail(tile, tile.spoiler, Modifier.fillMaxSize())
            if (tile.copying)
                CircularProgressIndicator(
                    Modifier.align(Alignment.Center).size(20.dp),
                    strokeWidth = 2.dp,
                )
            FilledTonalIconButton(
                onClick = remove,
                enabled = enabled,
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier.align(Alignment.TopEnd).size(32.dp),
            ) {
                Icon(
                    Icons.Outlined.Close,
                    ui(R.string.remove_named, tile.filename),
                    Modifier.size(18.dp),
                )
            }
        }
        Text(
            tile.filename,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.labelSmall,
        )
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                if (tile.sizeBytes >= 0) attachmentSize(tile.sizeBytes) else "",
                Modifier.weight(1f),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (tile.spoiler)
                Icon(
                    Icons.Outlined.VisibilityOff,
                    ui(R.string.attachment_spoiler),
                    Modifier.size(12.dp),
                )
            if (tile.anonymized)
                Icon(
                    Icons.Outlined.Shield,
                    ui(R.string.attachment_metadata_removed),
                    Modifier.size(12.dp),
                )
        }
    }
}

internal fun captureName(prefix: String, extension: String) =
    "$prefix ${SimpleDateFormat("yyyy-MM-dd HH.mm.ss", Locale.ROOT).format(Date())}.$extension"
