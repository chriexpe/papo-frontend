@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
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
    key(model) {
        NativeAttachmentActions(
            enabled,
            onGallery = {
                galleryOwner = model.pickerOwnerKey
                runCatching {
                    gallery.launch(
                        PickVisualMediaRequest(
                            ActivityResultContracts.PickVisualMedia.ImageAndVideo
                        )
                    )
                }
                    .onFailure {
                        model.report(R.string.no_gallery_picker_is_available_on_this_device)
                    }
            },
            onFiles = {
                filesOwner = model.pickerOwnerKey
                runCatching { files.launch(arrayOf("*/*")) }
                    .onFailure { model.report(R.string.no_file_picker_is_available_on_this_device) }
            },
            onCamera = {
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
            },
            onRecord = {
                microphoneOwner = model.pickerOwnerKey
                if (
                    ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) ==
                        PackageManager.PERMISSION_GRANTED
                )
                    onRecord()
                else microphone.launch(Manifest.permission.RECORD_AUDIO)
            },
            modifier = modifier,
        )
    }
}
