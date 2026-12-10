package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException

/**
 * The options sheet borrows the captured original; only Apply publishes tentative descriptor
 * fields.
 */
@Composable
internal fun SdkImageAttachmentOptions(
    session: FfiSession,
    original: FfiOutgoingAttachment,
    onApply: (FfiOutgoingAttachment) -> Unit,
    onDismiss: () -> Unit,
) {
    val staged = rememberAttachmentPreview(original.payload)
    var inspection by remember(staged) { mutableStateOf<FfiAttachmentInspection?>(null) }
    var failed by remember(staged) { mutableStateOf(false) }
    LaunchedEffect(session, staged) {
        if (staged != null) {
            try {
                val result = session.inspectAttachment(staged)
                // This sheet only needs kind/header facts. A future trim editor opens its own grid.
                inspection =
                    if (result is FfiAttachmentInspection.Media) {
                        result.info.trimming?.close()
                        FfiAttachmentInspection.Media(result.info.copy(trimming = null))
                    } else result
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                failed = true
            }
        }
    }
    var editing by remember(original) { mutableStateOf<ImageEditRequest?>(null) }
    SdkAttachmentOptions(
        original,
        onApply,
        onDismiss,
        inspection,
        failed,
        onEditImage = { name, edit, apply -> editing = ImageEditRequest(name, edit, apply) },
    )
    val requested = editing
    val info = (inspection as? FfiAttachmentInspection.Image)?.info
    if (requested != null && info != null && staged != null) {
        val source =
            remember(session, staged) { sdkMediaImage(SdkMediaInput.Staged(session, staged)) }
        NativeImageEditor(
            source,
            requested.filename,
            info.width.toInt(),
            info.height.toInt(),
            ImageEditPurpose.Attachment,
            onDismiss = { editing = null },
            onApply = { crop, _ ->
                requested.apply(requested.edit.copy(crop = crop))
                editing = null
            },
            initialCrop = requested.edit.crop,
            quarterTurns = requested.edit.quarterTurns.toInt(),
        )
    }
}

/** Native dialog continuation, never a preparation job or another copy of attachment bytes. */
private data class ImageEditRequest(
    val filename: String,
    val edit: FfiAttachmentEdit,
    val apply: (FfiAttachmentEdit) -> Unit,
)
