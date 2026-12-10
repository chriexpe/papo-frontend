package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import com.papo.sdk.generated.FfiMediaSave
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiSaveFailure
import com.papo.sdk.generated.FfiSaveState
import com.papo.sdk.generated.FfiSaveSubscription
import com.papo.sdk.generated.FfiSaveTarget
import java.io.File
import java.io.IOException
import java.io.OutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

internal class SdkSaveFailed(val reason: FfiSaveFailure) : IOException("SDK media save failed")

/**
 * Existing SDK save contracts keep their size/availability policy. The temporary file is an
 * unpublished native destination, never a media cache; Android then publishes it through SAF or
 * MediaStore. Other source kinds are copied directly from their SDK-admitted representation.
 */
internal suspend fun saveSdkMediaDownload(
    context: Context,
    input: SdkMediaInput,
    name: String,
    mime: String,
): Uri =
    withSdkMediaAction(input) {
        val source = (input as? SdkMediaInput.Source)?.source
        if (source !is FfiMediaSource.Attachment && source !is FfiMediaSource.EmbedImage)
            return@withSdkMediaAction saveMediaDownload(context, name, mime) { output ->
                copySdkMedia(input, output)
            }

        withSdkSavedFile(context, input) { file -> saveMediaDownload(context, file, name, mime) }
    }

/** Native external-view export, deliberately created only by an explicit Open action. */
internal suspend fun openSdkMediaFile(context: Context, input: SdkMediaInput, name: String): Uri =
    withSdkMediaAction(input) {
        withSdkSavedFile(context, input, keep = true) { file ->
            androidx.core.content.FileProvider.getUriForFile(
                context,
                "${context.packageName}.files",
                file,
                name,
            )
        }
    }

private suspend fun <T> withSdkSavedFile(
    context: Context,
    input: SdkMediaInput,
    keep: Boolean = false,
    publish: suspend (File) -> T,
): T {
    val source = (input as? SdkMediaInput.Source)?.source
    val directory =
        if (keep)
            File(context.cacheDir, "media-exports").apply {
                mkdirs()
                // Preserve the original native Open export lifetime; these are explicit user
                // exports.
                listFiles()
                    .orEmpty()
                    .filter {
                        System.currentTimeMillis() - it.lastModified() > 24 * 60 * 60 * 1000L
                    }
                    .forEach { it.delete() }
            }
        else context.cacheDir
    val file = File.createTempFile("papo-save-", ".pending", directory)
    var published = false
    var job: FfiMediaSave? = null
    var observer: FfiSaveSubscription? = null
    var terminal: FfiSaveState? = null
    var failure: Throwable? = null
    return try {
        if (source is FfiMediaSource.Attachment || source is FfiMediaSource.EmbedImage) {
            val target = FfiSaveTarget.File(file.absolutePath)
            val save =
                when (source) {
                    is FfiMediaSource.Attachment -> input.session.saveAttachment(source.id, target)
                    is FfiMediaSource.EmbedImage ->
                        input.session.saveEmbedImage(source.embed, source.revision, target)
                    else -> error("Unreachable save source")
                }
            job = save
            val subscription = save.subscribe()
            observer = subscription
            val completed = subscription.terminal()
            terminal = completed
            if (completed is FfiSaveState.Failed) throw SdkSaveFailed(completed.reason)
        } else file.outputStream().use { copySdkMedia(input, it) }
        currentCoroutineContext().ensureActive()
        val result = publish(file)
        published = keep
        result
    } catch (error: Throwable) {
        failure = error
        throw error
    } finally {
        try {
            withContext(NonCancellable + Dispatchers.IO) {
                try {
                    val pendingSave = job
                    if (pendingSave != null && terminal == null) {
                        pendingSave.cancel()
                        // A cancelled foreign pull may still be unwinding. A fresh atomic
                        // snapshot observes drain without re-entering that single-pull owner.
                        observer?.use { it.cancel() }
                        val completion = pendingSave.subscribe()
                        observer = completion
                        terminal = completion.terminal()
                    }
                } finally {
                    try {
                        observer?.use { it.cancel() }
                    } finally {
                        try {
                            job?.use { it.release() }
                        } finally {
                            // A failed observation cannot establish native drain. Never unlink
                            // a destination whose SDK writer might still be finishing.
                            if (
                                !published &&
                                    (job == null || terminal != null) &&
                                    file.exists() &&
                                    !file.delete()
                            )
                                throw IOException("Could not remove the unpublished media file")
                        }
                    }
                }
            }
        } catch (cleanup: Exception) {
            if (failure != null) failure.addSuppressed(cleanup) else throw cleanup
        }
    }
}

private suspend fun copySdkMedia(input: SdkMediaInput, output: OutputStream) {
    input.openReader().use { reader ->
        var positionBytes = 0L
        while (true) {
            currentCoroutineContext().ensureActive()
            val bytes = reader.read(positionBytes, 64 * 1024)
            if (bytes.isEmpty()) break
            output.write(bytes)
            positionBytes += bytes.size
        }
    }
}

private suspend fun FfiSaveSubscription.terminal(): FfiSaveState {
    while (true) {
        when (val state = next()) {
            is FfiSaveState.Saving -> Unit
            is FfiSaveState.Saved,
            is FfiSaveState.Failed -> return state
            null -> throw IOException("Media save ended without a completion result")
        }
    }
}

/** A late native action cannot enter a released foreign session. */
private suspend fun <T> withSdkMediaAction(input: SdkMediaInput, action: suspend () -> T): T {
    val admitted =
        input.owner.coroutineScope.async(Dispatchers.IO) {
            currentCoroutineContext().ensureActive()
            action()
        }
    try {
        return admitted.await()
    } finally {
        withContext(NonCancellable) { admitted.cancelAndJoin() }
    }
}
