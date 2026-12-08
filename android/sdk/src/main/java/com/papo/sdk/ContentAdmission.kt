package com.papo.sdk

import android.content.ContentResolver
import android.net.Uri
import com.papo.sdk.generated.FfiAttachmentInput
import com.papo.sdk.generated.FfiPendingAttachment
import com.papo.sdk.generated.FfiSession
import java.io.InputStream
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import kotlinx.coroutines.withContext

/** Platform source failures carry no URI, path, provider message or credential details. */
sealed class ContentAdmissionException : Exception() {
    class AccessDenied : ContentAdmissionException()

    class Unavailable : ContentAdmissionException()

    class ReadFailed : ContentAdmissionException()
}

/**
 * Copies a granted Android content source directly into the SDK's protected staging admission.
 *
 * At most one 64-KiB chunk is awaiting native admission. There is no whole-file Kotlin buffer,
 * temporary Android attachment cache, transport, or second quota. The caller owns the returned
 * pending handle and can await it or include it in an SDK draft/outgoing operation.
 *
 * Provider reads run off the UI/native runtime. Cancellation requests thread interruption; a
 * provider that ignores it can delay actual source release. It never keeps a native callback thread
 * blocked.
 */
suspend fun FfiSession.stageContent(
    resolver: ContentResolver,
    uri: Uri,
): FfiPendingAttachment {
    var nativeInput: FfiAttachmentInput? = null
    var pending: FfiPendingAttachment? = null
    var source: InputStream? = null
    suspend fun closeSource() {
        val held = source ?: return
        source = null
        withContext(NonCancellable + Dispatchers.IO) {
            try {
                held.close()
            } catch (_: Exception) {
                // Provider close has no authority over a completed native staging commit.
            }
        }
    }
    try {
        withContext(Dispatchers.IO) {
            val input = beginAttachmentInput()
            nativeInput = input
            pending = input.pending()
            // A provider may ignore thread interruption. This independent cancellation path can
            // still stop SDK staging promptly without claiming that the Android read/FD drained.
            val cancelInput =
                launch(Dispatchers.Default, start = CoroutineStart.UNDISPATCHED) {
                    try {
                        awaitCancellation()
                    } finally {
                        input.cancel()
                    }
                }
            try {
                // Keep the resource reachable even when coroutine dispatch discards a completed
                // open result because the caller was canceled at that exact boundary.
                providerCall(opening = true) { source = resolver.openInputStream(uri) }
                val content = source ?: throw ContentAdmissionException.Unavailable()
                val chunk = ByteArray(65536)
                while (true) {
                    currentCoroutineContext().ensureActive()
                    val count = providerCall(opening = false) { content.read(chunk) }
                    if (count < 0) break
                    if (count == 0) continue
                    input.write(chunk.copyOf(count))
                }
                input.finish()
            } finally {
                withContext(NonCancellable) { cancelInput.cancelAndJoin() }
            }
        }
        // Any cancellation during descriptor closure must still pass through the catch below.
        // Never suspend in finally after publishing ownership of a successful pending result.
        closeSource()
        currentCoroutineContext().ensureActive()
        return checkNotNull(pending)
    } catch (failure: Throwable) {
        nativeInput?.cancel()
        pending?.let {
            it.release()
            it.close()
        }
        throw failure
    } finally {
        nativeInput?.close()
        closeSource()
    }
}

/**
 * Translate only platform calls. Native typed admission errors and coroutine cancellation survive.
 */
private suspend fun <Value> providerCall(opening: Boolean, work: () -> Value): Value =
    try {
        runInterruptible { work() }
    } catch (canceled: CancellationException) {
        throw canceled
    } catch (failure: Exception) {
        currentCoroutineContext().ensureActive()
        when {
            failure is SecurityException -> throw ContentAdmissionException.AccessDenied()
            opening -> throw ContentAdmissionException.Unavailable()
            else -> throw ContentAdmissionException.ReadFailed()
        }
    }
