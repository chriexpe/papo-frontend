package io.github.chriexpe.papo.compose

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import com.papo.sdk.generated.*

/**
 * SDK fixed-role image form. Its retained caller owns the original source and operation receipt.
 */
@Composable
internal fun MediaEditor(
    selection: ImageSelection,
    target: ImageOperationTarget,
    onDismiss: () -> Unit,
    onApply: (FfiAttachmentEdit, String) -> Unit,
    busy: Boolean = false,
    error: String? = null,
    initialEdit: FfiAttachmentEdit? = null,
    profileName: String = "",
    profilePreview: @Composable (Modifier) -> Unit = {},
) {
    val original = remember(selection, initialEdit) { initialEdit ?: defaultAttachmentEdit() }
    val purpose =
        when (target) {
            ImageOperationTarget.Avatar,
            is ImageOperationTarget.Webhook -> ImageEditPurpose.Avatar
            ImageOperationTarget.Banner -> ImageEditPurpose.Banner
            ImageOperationTarget.ServerIcon -> ImageEditPurpose.ServerIcon
            is ImageOperationTarget.Sticker -> ImageEditPurpose.Sticker
        }
    val animatedOriginal =
        selection.info.animated &&
            target is ImageOperationTarget.Sticker &&
            selection.info.format == FfiImageFormat.GIF
    if (selection.info.animated && !animatedOriginal) {
        AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(ui(R.string.edit_image)) },
            text = { Text(ui(R.string.sdk_image_animation_unsupported)) },
            confirmButton = { TextButton(onClick = onDismiss) { Text(ui(R.string.done)) } },
        )
        return
    }
    val image =
        remember(selection) {
            sdkMediaImage(SdkMediaInput.Staged(selection.session, selection.source))
        }
    NativeImageEditor(
        image,
        selection.filename,
        selection.info.width.toInt(),
        selection.info.height.toInt(),
        purpose,
        onDismiss,
        { crop, name -> onApply(original.copy(crop = crop), name) },
        editable = !selection.info.animated,
        busy = busy,
        error = error,
        initialCrop = original.crop,
        quarterTurns = original.quarterTurns.toInt(),
        initialName = (target as? ImageOperationTarget.Sticker)?.name?.takeIf(String::isNotBlank),
        profileName = profileName,
        profilePreview = profilePreview,
    )
}
