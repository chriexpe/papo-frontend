package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import com.papo.sdk.generated.FfiAnonymize
import com.papo.sdk.generated.FfiAttachmentEdit
import com.papo.sdk.generated.FfiAttachmentInput
import com.papo.sdk.generated.FfiAttachmentInspection
import com.papo.sdk.generated.FfiAttachmentPayload
import com.papo.sdk.generated.FfiAvException
import com.papo.sdk.generated.FfiImageException
import com.papo.sdk.generated.FfiOutgoingAttachment
import com.papo.sdk.generated.FfiOutgoingException
import com.papo.sdk.generated.FfiStagedAttachment
import com.papo.sdk.generated.defaultAttachmentEdit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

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
    val inspection: TileInspection = TileInspection.Unknown,
    val picture: PictureFacts? = null,
) {
    val image: Boolean
        get() = mime.startsWith("image/")

    val video: Boolean
        get() = mime.startsWith("video/")

    /**
     * Whether the file is sent cleaned of what does not show the picture or play the sound: Remove
     * metadata on, and a file the SDK cleans (desktop's rule). A cleaned file goes under a random
     * name.
     */
    val anonymized: Boolean
        get() = edit.anonymize != FfiAnonymize.OFF && inspection == TileInspection.Cleanable

    /** Whether it goes under a random name: chosen, or cleaned. */
    val renamed: Boolean
        get() = anonymized || edit.randomName

    /** Whether the image editor can frame it: a still picture the SDK read, shown from its file. */
    val editable: Boolean
        get() = preview != null && picture != null && !picture.animated

    /** The part of the picture that goes, as the thumbnails show it; none for the whole. */
    val shownCrop: CropFrame?
        get() {
            val facts = picture ?: return null
            val rect = edit.crop ?: return null
            return CropFrame.of(rect, facts.width, facts.height)
        }

    /** The staged bytes, once the copy is done; none for a restored draft's file. */
    suspend fun staged(): FfiStagedAttachment? =
        when (val bytes = payload) {
            is FfiAttachmentPayload.Staged -> bytes.file
            is FfiAttachmentPayload.Pending -> bytes.file.wait()
            else -> null
        }

    fun outgoing() = FfiOutgoingAttachment(filename, payload, edit, spoiler)
}

/** What the SDK read of a picture: its size as displayed, and whether it moves. */
internal data class PictureFacts(val width: Int, val height: Int, val animated: Boolean)

/** One inspection's outcome: what cleaning can do, and the picture's facts when it is one. */
internal data class TileReading(val inspection: TileInspection, val picture: PictureFacts? = null)

/** What the SDK found the staged file to be, as far as cleaning it goes. */
internal enum class TileInspection {
    /** Not read yet, or the read failed for a reason that says nothing of the file. */
    Unknown,
    /** A picture, audio or video the SDK can rewrite. */
    Cleanable,
    /** A file the SDK recognises but cannot clean: cleaning it would be refused at Send. */
    Uncleanable,
    /** Any other file: it goes as it is. */
    Other,
}

/** Desktop's reading of an inspection's outcome. */
internal suspend fun AccountScope.inspect(staged: FfiStagedAttachment): TileReading =
    try {
        when (val found = session.inspectAttachment(staged)) {
            is FfiAttachmentInspection.Image ->
                TileReading(
                    TileInspection.Cleanable,
                    PictureFacts(
                        found.info.width.toInt(),
                        found.info.height.toInt(),
                        found.info.animated,
                    ),
                )
            is FfiAttachmentInspection.Media -> TileReading(TileInspection.Cleanable)
            else -> TileReading(TileInspection.Other)
        }
    } catch (cancellation: kotlin.coroutines.cancellation.CancellationException) {
        throw cancellation
    } catch (failure: FfiOutgoingException.Image) {
        TileReading(
            if (failure.reason is FfiImageException.Source) TileInspection.Unknown
            else TileInspection.Uncleanable
        )
    } catch (failure: FfiOutgoingException.Media) {
        TileReading(
            if (failure.reason is FfiAvException.Source) TileInspection.Unknown
            else TileInspection.Uncleanable
        )
    } catch (_: Exception) {
        TileReading(TileInspection.Unknown)
    }

/** Bytes copied into the SDK's staging per write: the most one `write` takes (64 KiB). */
private const val COPY_CHUNK_BYTES = 64 * 1024

/** Copies the file at [uri] into the SDK's staging input, chunk by chunk, off the main thread. */
internal suspend fun FfiAttachmentInput.copyFrom(context: Context, uri: Uri) {
    withContext(Dispatchers.IO) {
        val stream = context.contentResolver.openInputStream(uri) ?: error("unreadable")
        stream.use {
            val buffer = ByteArray(COPY_CHUNK_BYTES)
            while (true) {
                val read = it.read(buffer)
                if (read < 0) break
                if (read > 0) write(buffer.copyOf(read))
            }
        }
    }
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
