package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.PlaybackException
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSourceException
import androidx.media3.datasource.DataSpec
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiMediaStream
import com.papo.sdk.generated.FfiRangeSource
import java.io.File
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext

/**
 * One picture, clip or file as the SDK addresses it: an account's session and a media source. Every
 * read goes through the SDK, which authorizes it, pins it to the server and keeps the bounded media
 * store; nothing here holds credentials or addresses. [identity] names the account and the source,
 * so equal media share decoded bitmaps, players and waveforms.
 */
internal class SdkMedia(val scope: AccountScope, val source: FfiMediaSource) {
    val identity: String = "${scope.account.serverId}/${scope.account.userId}/${source.identity()}"

    override fun equals(other: Any?) = other is SdkMedia && identity == other.identity

    override fun hashCode() = identity.hashCode()

    override fun toString() = "SdkMedia(${source.javaClass.simpleName})"
}

internal fun AccountScope.media(source: FfiMediaSource) = SdkMedia(this, source)

/** A stable text name of a source; never sent anywhere, only compared and used as a cache key. */
private fun FfiMediaSource.identity(): String =
    when (this) {
        is FfiMediaSource.Blob -> "blob/$mediaId"
        FfiMediaSource.ServerIcon -> "server-icon"
        is FfiMediaSource.OwnedGif -> "owned-gif/$id"
        is FfiMediaSource.Attachment -> "attachment/$id"
        is FfiMediaSource.Thumbnail -> "thumbnail/$id"
        is FfiMediaSource.EmbedVideo -> "embed-video/$id"
        is FfiMediaSource.EmbedImage -> "embed-image/$embed/$revision"
        is FfiMediaSource.Range -> {
            val inner =
                when (val range = source) {
                    is FfiRangeSource.Blob -> "blob/${range.mediaId}"
                    is FfiRangeSource.Attachment -> "attachment/${range.id}"
                    is FfiRangeSource.EmbedVideo -> "embed-video/${range.id}"
                }
            "range/$inner/$startBytes-$endBytes"
        }
        is FfiMediaSource.UserAvatar -> "user-avatar/$user"
        is FfiMediaSource.WebhookAvatar -> "webhook-avatar/$webhook"
        is FfiMediaSource.External -> "external/$url"
        is FfiMediaSource.Emoji -> "emoji/$id/$revision"
        FfiMediaSource.Unsupported -> "unsupported"
    }

/** The largest single read asked of the SDK; reads stay bounded whatever the caller asks. */
private const val STREAM_CHUNK_BYTES = 256 * 1024

/**
 * Media3 reads a clip through the SDK's ranged stream. Each open starts a stream at the asked
 * position; Media3 runs this on its loader threads, so the blocking reads never touch the main
 * thread.
 */
@OptIn(UnstableApi::class)
internal class SdkMediaDataSource(private val media: SdkMedia) : BaseDataSource(true) {
    private var stream: FfiMediaStream? = null
    private var uri: Uri? = null
    private var position = 0uL
    private var end: ULong? = null

    override fun open(dataSpec: DataSpec): Long {
        transferInitializing(dataSpec)
        val opened =
            try {
                runBlocking { media.scope.session.mediaStream(media.source) }
            } catch (failure: Exception) {
                throw DataSourceException(failure, PlaybackException.ERROR_CODE_IO_UNSPECIFIED)
            }
        stream = opened
        uri = dataSpec.uri
        position = dataSpec.position.toULong()
        val total = opened.totalBytes()
        if (total != null && position > total)
            throw DataSourceException(PlaybackException.ERROR_CODE_IO_READ_POSITION_OUT_OF_RANGE)
        end =
            if (dataSpec.length != C.LENGTH_UNSET.toLong()) position + dataSpec.length.toULong()
            else total
        transferStarted(dataSpec)
        return end?.let { (it - position).toLong() } ?: C.LENGTH_UNSET.toLong()
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        if (length == 0) return 0
        val open = stream ?: throw IOException("closed")
        val remaining = end?.let { it - position }
        if (remaining == 0uL) return C.RESULT_END_OF_INPUT
        var wanted = minOf(length, STREAM_CHUNK_BYTES).toULong()
        if (remaining != null) wanted = minOf(wanted, remaining)
        val bytes =
            try {
                runBlocking { open.read(position, wanted.toUInt()) }
            } catch (failure: Exception) {
                throw DataSourceException(failure, PlaybackException.ERROR_CODE_IO_UNSPECIFIED)
            }
        if (bytes.isEmpty()) return C.RESULT_END_OF_INPUT
        bytes.copyInto(buffer, offset)
        position += bytes.size.toULong()
        bytesTransferred(bytes.size)
        return bytes.size
    }

    override fun getUri(): Uri? = uri

    override fun close() {
        val open = stream ?: return
        stream = null
        uri = null
        open.release()
        open.close()
        transferEnded()
    }

    class Factory(private val media: SdkMedia) : DataSource.Factory {
        override fun createDataSource(): DataSource = SdkMediaDataSource(media)
    }
}

/**
 * The platform's extractor reads the same ranged stream (for waveforms and video posters). Its
 * reads are blocking by contract; callers run it off the main thread.
 */
internal class SdkExtractorSource private constructor(private val stream: FfiMediaStream) :
    android.media.MediaDataSource() {
    override fun getSize(): Long = stream.totalBytes()?.toLong() ?: -1

    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
        if (size == 0) return 0
        val total = stream.totalBytes()
        if (position < 0 || (total != null && position.toULong() >= total)) return -1
        val bytes = runBlocking {
            stream.read(position.toULong(), minOf(size, STREAM_CHUNK_BYTES).toUInt())
        }
        if (bytes.isEmpty()) return -1
        bytes.copyInto(buffer, offset)
        return bytes.size
    }

    private val closed = java.util.concurrent.atomic.AtomicBoolean(false)

    // The platform extractor closes its source itself, and callers close it again.
    override fun close() {
        if (!closed.compareAndSet(false, true)) return
        stream.release()
        stream.close()
    }

    companion object {
        suspend fun open(media: SdkMedia) =
            SdkExtractorSource(media.scope.session.mediaStream(media.source))
    }
}

/**
 * Copies a file out through the SDK into the app's short-lived export folder, for Open with and
 * Download. Exports older than a day are removed first, as before. A source the SDK streams by
 * range (an attachment, a clip, a blob, an owned GIF) is read that way; a picture the SDK only
 * fetches whole (a link preview's) is read through that fetch. A failure, including one acquiring
 * the source, leaves no export behind.
 */
internal suspend fun SdkMedia.export(context: Context, name: String): File =
    withContext(Dispatchers.IO) {
        val directory = File(context.cacheDir, "media-exports").apply { mkdirs() }
        directory
            .listFiles()
            .orEmpty()
            .filter { System.currentTimeMillis() - it.lastModified() > 24 * 60 * 60 * 1000L }
            .forEach { it.delete() }
        val extension =
            name.substringAfterLast('.', "bin").filter(Char::isLetterOrDigit).take(12).ifBlank {
                "bin"
            }
        val temporary = File.createTempFile("media-", ".$extension", directory)
        try {
            temporary.outputStream().buffered().use { output ->
                if (streamsByRange(source)) {
                    val stream = scope.session.mediaStream(source)
                    try {
                        copyChunks(output) { offset ->
                            stream.read(offset, STREAM_CHUNK_BYTES.toUInt())
                        }
                    } finally {
                        stream.release()
                        stream.close()
                    }
                } else {
                    val fetched = scope.session.mediaFetch(source)
                    try {
                        copyChunks(output) { offset ->
                            fetched.read(offset, STREAM_CHUNK_BYTES.toUInt())
                        }
                    } finally {
                        fetched.release()
                        fetched.close()
                    }
                }
            }
            temporary
        } catch (failure: Exception) {
            temporary.delete()
            throw failure
        }
    }

/** The sources the SDK's range stream accepts; every other picture is read through its fetch. */
private fun streamsByRange(source: FfiMediaSource): Boolean =
    source is FfiMediaSource.Attachment ||
        source is FfiMediaSource.EmbedVideo ||
        source is FfiMediaSource.Blob ||
        source is FfiMediaSource.OwnedGif

private suspend fun copyChunks(
    output: java.io.OutputStream,
    read: suspend (ULong) -> ByteArray,
) {
    var offset = 0uL
    while (true) {
        val chunk = read(offset)
        if (chunk.isEmpty()) break
        output.write(chunk)
        offset += chunk.size.toULong()
    }
}
