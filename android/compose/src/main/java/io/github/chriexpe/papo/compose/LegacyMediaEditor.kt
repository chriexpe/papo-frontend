package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.compose.runtime.*
import io.github.chriexpe.papo.core.MediaCrop
import io.github.chriexpe.papo.core.MediaEditPurpose
import io.github.chriexpe.papo.core.PreparedMediaImage
import io.github.chriexpe.papo.core.inspectMediaImage
import io.github.chriexpe.papo.core.prepareMediaImage
import java.io.File
import kotlin.math.min
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * A local edit source. Picked sources are temporary; an existing attachment stays untouched until
 * its edited replacement has been saved to the draft.
 */
internal data class MediaEditorSource(
    val path: String,
    val name: String,
    val width: Int,
    val height: Int,
    val temporary: Boolean = false,
) {
    companion object {
        suspend fun read(context: Context, uri: Uri): MediaEditorSource =
            withContext(Dispatchers.IO) {
                val directory = context.cacheDir.resolve("image-editor").apply { mkdirs() }
                directory
                    .listFiles()
                    .orEmpty()
                    .filter {
                        System.currentTimeMillis() - it.lastModified() > 24 * 60 * 60 * 1000L
                    }
                    .forEach(File::delete)
                val name =
                    context.contentResolver
                        .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                        ?.use { if (it.moveToFirst()) it.getString(0) else null }
                        .orEmpty()
                        .ifBlank { "image" }
                val copy = File.createTempFile("source-", ".image", directory)
                try {
                    requireNotNull(context.contentResolver.openInputStream(uri)) {
                            ui(R.string.couldn_t_open_this_image)
                        }
                        .use { input ->
                            copy.outputStream().use { output ->
                                val buffer = ByteArray(65536)
                                var total = 0L
                                while (true) {
                                    val count = input.read(buffer)
                                    if (count < 0) break
                                    total += count
                                    require(total <= 32L * 1024 * 1024) {
                                        ui(R.string.choose_an_image_up_to_32_mb)
                                    }
                                    output.write(buffer, 0, count)
                                }
                            }
                        }
                    val info = inspectMediaImage(copy.absolutePath)
                    MediaEditorSource(
                        copy.absolutePath,
                        name,
                        info.width.toInt(),
                        info.height.toInt(),
                        true,
                    )
                } catch (error: Throwable) {
                    copy.delete()
                    throw error
                }
            }

        suspend fun attachment(file: PendingAttachment): MediaEditorSource =
            withContext(Dispatchers.IO) {
                val info = inspectMediaImage(file.path)
                MediaEditorSource(file.path, file.name, info.width.toInt(), info.height.toInt())
            }
    }
}

/** Fractions of the oriented source, shared by the preview and native export. */
internal fun mediaCrop(
    width: Int,
    height: Int,
    aspect: Float,
    zoom: Float,
    centerX: Float,
    centerY: Float,
): MediaCrop {
    require(
        width > 0 &&
            height > 0 &&
            aspect.isFinite() &&
            aspect > 0 &&
            zoom.isFinite() &&
            centerX.isFinite() &&
            centerY.isFinite()
    )
    val cropWidth = min(1f, height.toFloat() * aspect / width) / zoom.coerceIn(1f, 6f)
    val cropHeight = (cropWidth * width / (aspect * height)).coerceAtMost(1f)
    val x = centerX.coerceIn(cropWidth / 2, 1 - cropWidth / 2) - cropWidth / 2
    val y = centerY.coerceIn(cropHeight / 2, 1 - cropHeight / 2) - cropHeight / 2
    return MediaCrop(x, y, cropWidth, cropHeight)
}

internal val PreparedMediaImage.mime
    get() =
        when (format) {
            "GIF" -> "image/gif"
            "JPEG" -> "image/jpeg"
            "PNG" -> "image/png"
            else -> "image/webp"
        }
internal val PreparedMediaImage.extension
    get() = if (format == "JPEG") "jpg" else format.lowercase()

/** Temporary legacy caller adapter, removed with the E10 production route switch. */
@Composable
internal fun MediaEditor(
    source: MediaEditorSource,
    purpose: MediaEditPurpose,
    server: ServerState,
    model: PapoViewModel,
    onDismiss: () -> Unit,
    onApply: suspend (PreparedMediaImage, String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    DisposableEffect(source.path) {
        onDispose { if (source.temporary) File(source.path).delete() }
    }
    CompositionLocalProvider(LocalProfileContext provides ProfileContext(server, model)) {
        NativeImageEditor(
            source = File(source.path),
            filename = source.name,
            sourceWidth = source.width,
            sourceHeight = source.height,
            purpose =
                when (purpose) {
                    MediaEditPurpose.AVATAR -> ImageEditPurpose.Avatar
                    MediaEditPurpose.BANNER -> ImageEditPurpose.Banner
                    MediaEditPurpose.SERVER_ICON -> ImageEditPurpose.ServerIcon
                    MediaEditPurpose.STICKER -> ImageEditPurpose.Sticker
                    else -> ImageEditPurpose.Attachment
                },
            onDismiss = onDismiss,
            onApply = { selected, name ->
                busy = true
                error = null
                scope.launch {
                    try {
                        val crop =
                            selected?.let {
                                MediaCrop(
                                    it.x.toFloat() / source.width,
                                    it.y.toFloat() / source.height,
                                    it.width.toFloat() / source.width,
                                    it.height.toFloat() / source.height,
                                )
                            } ?: MediaCrop(0f, 0f, 1f, 1f)
                        val output =
                            withContext(Dispatchers.IO) {
                                prepareMediaImage(source.path, crop, purpose)
                            }
                        onApply(output, name)
                        onDismiss()
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (failure: Exception) {
                        error = failure.message ?: ui(R.string.couldn_t_save_this_image)
                    } finally {
                        busy = false
                    }
                }
            },
            busy = busy,
            error = error,
            profileName = server.myName,
            profilePreview = { modifier -> UserAvatar(server.me, server.myName, modifier) },
        )
    }
}
