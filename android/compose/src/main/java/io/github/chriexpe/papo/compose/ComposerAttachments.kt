package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import com.papo.sdk.generated.FfiAnonymize
import com.papo.sdk.generated.FfiAttachmentEdit
import com.papo.sdk.generated.FfiAttachmentPayload
import com.papo.sdk.generated.FfiOutgoingAttachment
import com.papo.sdk.generated.defaultAttachmentEdit

/**
 * One file in the composer's tray. [payload] is the SDK's handle on its bytes: still copying
 * (Pending), staged, or restored from a saved draft; the SDK keeps them, so Send works while a copy
 * still runs. [preview] is the picked file's address, for a thumbnail while it is known.
 */
internal data class ComposerTile(
    val key: String,
    val filename: String,
    val mime: String,
    val sizeBytes: Long,
    val preview: Uri?,
    val payload: FfiAttachmentPayload,
    val edit: FfiAttachmentEdit = unchangedEdit(),
    val spoiler: Boolean = false,
    val copying: Boolean = false,
) {
    val image: Boolean
        get() = mime.startsWith("image/")

    val video: Boolean
        get() = mime.startsWith("video/")

    /** Whether the file is sent cleaned of what does not show the picture or play the sound. */
    val anonymized: Boolean
        get() = edit.anonymize != FfiAnonymize.OFF

    fun outgoing() = FfiOutgoingAttachment(filename, payload, edit, spoiler)
}

/** The SDK's default edit: the bytes go as staged. */
internal fun unchangedEdit(): FfiAttachmentEdit = defaultAttachmentEdit()

/** What the device says about a picked file: its shown name, size and type. */
internal data class PickedFile(val name: String, val sizeBytes: Long, val mime: String)

internal fun Context.describe(uri: Uri): PickedFile {
    var name = ""
    var size = -1L
    runCatching {
        contentResolver
            .query(
                uri,
                arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
                null,
                null,
                null,
            )
            ?.use { cursor ->
                if (cursor.moveToFirst()) {
                    name = cursor.getString(0).orEmpty()
                    if (!cursor.isNull(1)) size = cursor.getLong(1)
                }
            }
    }
    val mime =
        contentResolver.getType(uri)
            ?: MimeTypeMap.getSingleton()
                .getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
            ?: "application/octet-stream"
    return PickedFile(name.ifBlank { uri.lastPathSegment ?: "file" }, size, mime)
}

/** A restored attachment's type, from its name: the draft keeps no type of its own. */
internal fun mimeOf(name: String): String =
    MimeTypeMap.getSingleton()
        .getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
        ?: "application/octet-stream"
