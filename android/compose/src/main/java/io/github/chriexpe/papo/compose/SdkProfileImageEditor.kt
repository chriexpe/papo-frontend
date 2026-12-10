package io.github.chriexpe.papo.compose

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import com.papo.sdk.generated.FfiCropRect
import com.papo.sdk.generated.FfiStagedAttachment

/** The caller retains the source and dispatches its operation; this form only selects a crop. */
@Composable
internal fun SdkProfileImageEditor(
    selection: ImageSelection,
    purpose: ImageEditPurpose,
    onDismiss: () -> Unit,
    onApply: (FfiStagedAttachment, FfiCropRect?) -> Unit,
    busy: Boolean = false,
    error: String? = null,
    profileName: String = "",
    profilePreview: @Composable (Modifier) -> Unit = {},
    applyEnabled: Boolean = true,
) {
    if (selection.info.animated) {
        AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(ui(R.string.edit_image)) },
            text = { Text(ui(R.string.sdk_image_animation_unsupported)) },
            confirmButton = { TextButton(onClick = onDismiss) { Text(ui(R.string.done)) } },
        )
        return
    }
    val owner = requireSdkMediaOwner(selection.session)
    val image =
        remember(owner, selection) {
            sdkMediaImage(SdkMediaInput.Staged(owner, selection.source))
        }
    NativeImageEditor(
        source = image,
        filename = selection.filename,
        sourceWidth = selection.info.width.toInt(),
        sourceHeight = selection.info.height.toInt(),
        purpose = purpose,
        onDismiss = onDismiss,
        onApply = { crop, _ -> onApply(selection.source, crop) },
        busy = busy,
        error = error,
        profileName = profileName,
        sourceFormat = selection.info.format.name,
        sourceBytes = remember(selection) { selection.source.sizeBytes() },
        profilePreview = profilePreview,
        applyEnabled = applyEnabled,
    )
}
