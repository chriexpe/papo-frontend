package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiAttachmentEdit
import com.papo.sdk.generated.FfiOperationResult
import com.papo.sdk.generated.FfiOperations

/** The native form's selected destination; the SDK owns preparation, limits and authorization. */
internal sealed interface ImageOperationTarget {
    data object Avatar : ImageOperationTarget

    data object Banner : ImageOperationTarget

    data object ServerIcon : ImageOperationTarget

    data class Webhook(val id: String) : ImageOperationTarget

    data class Sticker(val name: String) : ImageOperationTarget
}

/**
 * Dispatches once through the original operations capability; its form owns the returned receipt.
 */
internal suspend fun applyImageOperation(
    operations: FfiOperations,
    selection: ImageSelection,
    edit: FfiAttachmentEdit,
    target: ImageOperationTarget,
): FfiOperationResult =
    when (target) {
        ImageOperationTarget.Avatar ->
            operations.updateAvatarFromImage(selection.source, edit.quarterTurns, edit.crop)
        ImageOperationTarget.Banner ->
            operations.updateBannerFromImage(selection.source, edit.quarterTurns, edit.crop)
        ImageOperationTarget.ServerIcon ->
            operations.updateServerImage(selection.source, edit.quarterTurns, edit.crop)
        is ImageOperationTarget.Webhook ->
            operations.updateWebhookImage(target.id, selection.source, edit.quarterTurns, edit.crop)
        is ImageOperationTarget.Sticker ->
            operations.createEmojiFromImage(
                target.name,
                selection.source,
                edit.quarterTurns,
                edit.crop,
            )
    }
