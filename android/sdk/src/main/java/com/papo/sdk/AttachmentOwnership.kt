package com.papo.sdk

import com.papo.sdk.generated.FfiAttachmentPayload
import com.papo.sdk.generated.FfiOutgoingMessage
import java.util.Collections
import java.util.IdentityHashMap

/**
 * Retires attachment capabilities exclusively owned by this payload. Use for an abandoned draft or
 * recovery snapshot; never dispose another editor's borrowed tile handles. Metadata-only observed
 * operation rows carry nothing to release. Immutable message/content handles are unaffected.
 */
fun FfiOutgoingMessage.releaseAttachmentSources() {
    val retired = Collections.newSetFromMap(IdentityHashMap<AutoCloseable, Boolean>())
    var first: Throwable? = null
    fun retire(file: AutoCloseable, release: () -> Unit) {
        if (!retired.add(file)) return
        try {
            try {
                release()
            } finally {
                file.close()
            }
        } catch (failure: Throwable) {
            if (first == null) first = failure else first?.addSuppressed(failure)
        }
    }
    for (attachment in attachments) {
        when (val payload = attachment.payload) {
            is FfiAttachmentPayload.Staged -> retire(payload.file) { payload.file.release() }
            is FfiAttachmentPayload.Pending -> retire(payload.file) { payload.file.release() }
            is FfiAttachmentPayload.Prepared -> retire(payload.file) { payload.file.release() }
            is FfiAttachmentPayload.Snapshot -> retire(payload.file) { payload.file.release() }
            is FfiAttachmentPayload.Observed,
            FfiAttachmentPayload.Released,
            FfiAttachmentPayload.Unsupported -> Unit
        }
    }
    first?.let { throw it }
}
