package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BrokenImage
import androidx.compose.material.icons.outlined.InsertDriveFile
import androidx.compose.material.icons.outlined.MusicNote
import androidx.compose.material3.Icon
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** The existing Desktop classifier reads only its bounded header through an exact-owner SDK pin. */
@Composable
internal fun rememberSdkAttachmentKind(
    owner: SdkSessionOwner,
    staged: FfiStagedAttachment?,
    name: String,
): State<FfiAttachmentKind?> =
    produceState<FfiAttachmentKind?>(null, owner, staged, name) {
        value = null
        if (staged == null) return@produceState
        try {
            value = sdkAttachmentKind(SdkMediaInput.Staged(owner, staged), name)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            value = null
        }
    }

internal suspend fun sdkAttachmentKind(input: SdkMediaInput, name: String): FfiAttachmentKind =
    input.openReader().use { reader ->
        val sizeBytes =
            checkNotNull(reader.lengthBytes) { "A staged preview must have a declared length" }
        val head = reader.read(0, attachmentPreviewHeadBytes().toInt())
        classifyAttachmentPreview(head, sizeBytes.toULong(), name)
    }

/** Original cropped image/video/audio/file thumbnail, without another native MIME policy. */
@Composable
internal fun SdkAttachmentThumbnail(
    owner: SdkSessionOwner,
    staged: FfiStagedAttachment,
    attachment: FfiOutgoingAttachment,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val input = remember(owner, staged) { SdkMediaInput.Staged(owner, staged) }
    val kind by rememberSdkAttachmentKind(owner, staged, attachment.filename)
    val scope = rememberSdkSurfaceScope(owner)
    var info by remember(staged) { mutableStateOf<FfiImageInfo?>(null) }
    var failed by remember(input) { mutableStateOf(false) }
    val previewEdit =
        remember(attachment.payload, attachment.edit, owner.isRetiring) {
            if (owner.isRetiring) defaultAttachmentEdit() else attachmentPreviewEdit(attachment)
        }
    val edited = previewEdit.crop != null || previewEdit.quarterTurns != 0u.toUByte()
    DisposableEffect(scope, staged, kind, edited) {
        val job = scope.launch {
            if (kind == FfiAttachmentKind.IMAGE && edited) {
                try {
                    info = owner.session.inspectImage(staged)
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    info = null
                }
            }
        }
        onDispose { job.cancel() }
    }
    Box(modifier, contentAlignment = Alignment.Center) {
        when (kind) {
            FfiAttachmentKind.IMAGE,
            FfiAttachmentKind.GIF -> {
                val source = remember(input) { sdkMediaImage(input) }
                val image = info
                if (failed) Icon(Icons.Outlined.BrokenImage, ui(R.string.image_unavailable))
                else if (image != null && edited) {
                    val turns = previewEdit.quarterTurns.toInt()
                    val width = if (turns % 2 == 0) image.width else image.height
                    val height = if (turns % 2 == 0) image.height else image.width
                    CroppedEditorImage(
                        source,
                        image.width.toInt(),
                        image.height.toInt(),
                        turns,
                        previewEdit.crop ?: FfiCropRect(0u, 0u, width, height),
                        Modifier.fillMaxSize(),
                        cover = true,
                    )
                } else
                    ManagedAsyncImage(
                        source,
                        attachment.filename,
                        MediaImages.loader(context),
                        Modifier.fillMaxSize(),
                        ContentScale.Crop,
                        onError = { failed = true },
                    )
            }
            FfiAttachmentKind.VIDEO ->
                VideoPoster(input, sdkMediaImage(input).identity, attachment.filename)
            FfiAttachmentKind.AUDIO -> Icon(Icons.Outlined.MusicNote, uiLabel("Audio"))
            else -> Icon(Icons.Outlined.InsertDriveFile, ui(R.string.attachment))
        }
    }
}

/** SDK snapshots distinguish an original staged source from already prepared pending output. */
private fun attachmentPreviewEdit(attachment: FfiOutgoingAttachment): FfiAttachmentEdit =
    when (val payload = attachment.payload) {
        is FfiAttachmentPayload.Staged -> attachment.edit
        is FfiAttachmentPayload.Snapshot -> {
            val original = runCatching { payload.file.staged() }.getOrNull()
            try {
                if (original != null) attachment.edit else defaultAttachmentEdit()
            } finally {
                try {
                    original?.release()
                } finally {
                    original?.close()
                }
            }
        }
        else -> defaultAttachmentEdit()
    }
