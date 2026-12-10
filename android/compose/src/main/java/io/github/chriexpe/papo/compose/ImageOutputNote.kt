package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*

/** Existing editor footer, using shared fixed limits and Desktop's truthful attachment note. */
internal fun imageOutputNote(
    purpose: ImageEditPurpose,
    width: Int,
    height: Int,
    crop: FfiCropRect,
    editable: Boolean,
    format: String,
    sourceBytes: ULong?,
): String {
    val fixed =
        when (purpose) {
            ImageEditPurpose.Avatar -> FfiFixedImage.AVATAR
            ImageEditPurpose.Banner -> FfiFixedImage.BANNER
            ImageEditPurpose.ServerIcon -> FfiFixedImage.SERVER_ICON
            ImageEditPurpose.Sticker -> FfiFixedImage.EMOJI
            ImageEditPurpose.Attachment -> null
        }
    if (fixed != null && editable) {
        val limits = fixedImageLimits(fixed)
        return ui(
            R.string.sdk_image_fixed_output,
            limits.widthPx.toString(),
            limits.heightPx.toString(),
            attachmentSize(limits.maxBytes.toLong()),
        )
    }
    if (editable && (crop.width != width.toUInt() || crop.height != height.toUInt()))
        return ui(
            R.string.sdk_image_edited_output,
            width.toString(),
            height.toString(),
            crop.width.toString(),
            crop.height.toString(),
            format,
        )
    return listOf(
            "$width × $height",
            format,
            sourceBytes?.let { attachmentSize(it.toLong()) }.orEmpty(),
        )
        .filter { it.isNotBlank() }
        .joinToString(" · ")
}
