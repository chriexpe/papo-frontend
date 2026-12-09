package io.github.chriexpe.papo.compose

import android.content.ContentResolver
import android.net.Uri
import android.provider.OpenableColumns
import com.papo.sdk.generated.FfiAttachmentInput
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

internal suspend fun attachmentDisplayName(resolver: ContentResolver, uri: Uri): String =
    withContext(Dispatchers.IO) {
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor
            ->
            if (cursor.moveToFirst()) cursor.getString(0)?.takeIf { it.isNotBlank() } else null
        } ?: "attachment"
    }

/** Native provider reads feed the SDK's bounded pipe; there is no second attachment cache. */
internal suspend fun copyAttachmentInput(
    resolver: ContentResolver,
    uri: Uri,
    input: FfiAttachmentInput,
) =
    withContext(Dispatchers.IO) {
        try {
            val source = requireNotNull(resolver.openInputStream(uri))
            source.use {
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    currentCoroutineContext().ensureActive()
                    val count = it.read(buffer)
                    if (count < 0) break
                    if (count == 0) throw IOException("Attachment provider made no progress")
                    input.write(buffer.copyOf(count))
                }
                currentCoroutineContext().ensureActive()
                input.finish()
            }
        } catch (failure: Throwable) {
            // An incomplete provider read never becomes successful EOF. Preserve the original
            // error.
            try {
                input.cancel()
            } catch (cleanup: Throwable) {
                failure.addSuppressed(cleanup)
            }
            throw failure
        }
    }
