@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Native picker launch/result ownership. A stale result is never attached to a new session. */
@Composable
internal fun SdkAttachmentActions(
    model: SdkComposerViewModel,
    enabled: Boolean,
    onRecord: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val scope = rememberSdkSurfaceScope(model.owner)
    var expanded by remember(model) { mutableStateOf(false) }
    var galleryOwner by rememberSaveable { mutableStateOf("") }
    var filesOwner by rememberSaveable { mutableStateOf("") }
    var cameraOwner by rememberSaveable { mutableStateOf("") }
    var microphoneOwner by rememberSaveable { mutableStateOf("") }
    var cameraPath by rememberSaveable { mutableStateOf("") }
    val gallery =
        rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(10)) {
            uris ->
            if (galleryOwner == model.pickerOwnerKey) uris.forEach { model.addAttachment(it) }
            galleryOwner = ""
        }
    val files =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
            if (filesOwner == model.pickerOwnerKey) uris.forEach { model.addAttachment(it) }
            filesOwner = ""
        }
    val camera =
        rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { accepted ->
            val path = cameraPath
            cameraPath = ""
            if (path.isNotEmpty()) {
                val file = File(path)
                if (accepted && cameraOwner == model.pickerOwnerKey) {
                    val uri =
                        FileProvider.getUriForFile(context, "${context.packageName}.files", file)
                    model.addAttachment(uri, "Photo-${System.currentTimeMillis()}.jpg") {
                        file.delete()
                    }
                } else file.delete()
            }
            cameraOwner = ""
        }
    val microphone =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
            if (microphoneOwner == model.pickerOwnerKey) {
                if (allowed) onRecord()
                else model.report(R.string.microphone_permission_description)
            }
            microphoneOwner = ""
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
                Column(Modifier.width(184.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    AttachmentAction(ui(R.string.record_audio), Icons.Outlined.Mic) {
                        expanded = false
                        microphoneOwner = model.pickerOwnerKey
                        if (
                            ContextCompat.checkSelfPermission(
                                context,
                                Manifest.permission.RECORD_AUDIO,
                            ) == PackageManager.PERMISSION_GRANTED
                        )
                            onRecord()
                        else microphone.launch(Manifest.permission.RECORD_AUDIO)
                    }
                    AttachmentAction(ui(R.string.choose_files), Icons.Outlined.AttachFile) {
                        expanded = false
                        filesOwner = model.pickerOwnerKey
                        runCatching { files.launch(arrayOf("*/*")) }
                            .onFailure {
                                model.report(R.string.no_file_picker_is_available_on_this_device)
                            }
                    }
                    AttachmentAction(ui(R.string.sdk_camera), Icons.Outlined.PhotoCamera) {
                        expanded = false
                        scope.launch {
                            var file: File? = null
                            var launched = false
                            try {
                                file =
                                    withContext(Dispatchers.IO) {
                                        File.createTempFile(
                                            "sdk-camera-",
                                            ".jpg",
                                            File(context.filesDir, "uploads").apply { mkdirs() },
                                        )
                                    }
                                cameraPath = file.absolutePath
                                cameraOwner = model.pickerOwnerKey
                                camera.launch(
                                    FileProvider.getUriForFile(
                                        context,
                                        "${context.packageName}.files",
                                        file,
                                    )
                                )
                                launched = true
                            } catch (cancelled: CancellationException) {
                                throw cancelled
                            } catch (_: Exception) {
                                model.report(R.string.no_camera_app_is_available_on_this_device)
                            } finally {
                                if (!launched) {
                                    file?.delete()
                                    cameraPath = ""
                                }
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
                            galleryOwner = model.pickerOwnerKey
                            runCatching {
                                gallery.launch(
                                    PickVisualMediaRequest(
                                        ActivityResultContracts.PickVisualMedia.ImageAndVideo
                                    )
                                )
                            }
                                .onFailure {
                                    model.report(
                                        R.string.no_gallery_picker_is_available_on_this_device
                                    )
                                }
                        },
                        onLongClick = { expanded = !expanded },
                    )
                    .semantics { contentDescription = ui(R.string.open_gallery) },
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
