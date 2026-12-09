package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import com.papo.sdk.generated.FfiImageInfo
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiStagedAttachment

/** One form's original SDK source pin. An uncertain operation retains this selection unchanged. */
internal class ImageSelection(
    val session: FfiSession,
    val source: FfiStagedAttachment,
    val filename: String,
    val info: FfiImageInfo,
) : AutoCloseable {
    override fun close() {
        source.release()
        source.close()
    }

    companion object {
        suspend fun read(context: Context, session: FfiSession, uri: Uri): ImageSelection {
            val resolver = context.contentResolver
            val filename = attachmentDisplayName(resolver, uri)
            val input = session.beginAttachmentInput()
            val pending = input.pending()
            try {
                copyAttachmentInput(resolver, uri, input)
                val source = pending.wait()
                try {
                    return ImageSelection(session, source, filename, session.inspectImage(source))
                } catch (error: Throwable) {
                    source.release()
                    source.close()
                    throw error
                }
            } finally {
                input.cancel()
                input.close()
                pending.release()
                pending.close()
            }
        }
    }
}
