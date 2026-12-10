@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package io.github.chriexpe.papo.compose

import android.media.MediaDataSource
import android.net.Uri
import androidx.media3.common.C
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import com.papo.sdk.generated.FfiMediaSource
import java.io.IOException
import java.io.InputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

/**
 * Native playback gets SDK bytes through the original source, including each anonymous HLS part.
 */
internal fun sdkMediaFactory(input: SdkMediaInput): DataSource.Factory = DataSource.Factory {
    EncodedMediaDataSource(input is SdkMediaInput.Source) { uri ->
        input.forUri(uri).openReader()
    }
}

/** A player's staged source retains one admitted pin across seeks and fullscreen handoff. */
internal fun sdkPinnedMediaFactory(reader: EncodedMediaReader): DataSource.Factory =
    DataSource.Factory {
        EncodedMediaDataSource(false) {
            EncodedMediaReader(
                reader.lengthBytes,
                { offset, count -> reader.read(offset.toLong(), count.toInt()) },
                {},
            )
        }
    }

internal fun SdkMediaInput.uri(): Uri =
    when (this) {
        is SdkMediaInput.Source ->
            (source as? FfiMediaSource.External)?.url?.let(Uri::parse)
                ?: Uri.parse("papo-sdk://media")
        is SdkMediaInput.Staged -> Uri.parse("papo-sdk://staged")
    }

/**
 * The synthetic URI is a native playback locator, never an authority. Only external manifests may
 * select child URLs; each child still passes through the captured session's SDK validation.
 */
private fun SdkMediaInput.forUri(requestUri: Uri): SdkMediaInput {
    if (requestUri == uri()) return this
    if (this is SdkMediaInput.Source && source is FfiMediaSource.External)
        return copy(source = FfiMediaSource.External(requestUri.toString()))
    throw IOException("Media source cannot be retargeted")
}

internal class EncodedMediaDataSource(
    isNetwork: Boolean,
    private val acquire: suspend (Uri) -> EncodedMediaReader,
) : BaseDataSource(isNetwork) {
    @Volatile private var reader: BlockingMediaReader? = null
    private var opened = false
    private var currentUri: Uri? = null
    private var positionBytes = 0L
    private var remainingBytes: Long? = null

    override fun open(dataSpec: DataSpec): Long {
        check(reader == null)
        require(dataSpec.position >= 0)
        transferInitializing(dataSpec)
        val held = BlockingMediaReader()
        reader = held
        try {
            held.open { acquire(dataSpec.uri) }
            positionBytes = dataSpec.position
            val available =
                held.lengthBytes?.let { length ->
                    if (positionBytes > length)
                        throw IOException("Media position is outside the source")
                    length - positionBytes
                }
            remainingBytes =
                if (dataSpec.length == C.LENGTH_UNSET.toLong()) available
                else available?.let { minOf(it, dataSpec.length) } ?: dataSpec.length
            currentUri = dataSpec.uri
            opened = true
            transferStarted(dataSpec)
            return remainingBytes ?: C.LENGTH_UNSET.toLong()
        } catch (failure: Throwable) {
            reader = null
            try {
                held.close()
            } catch (cleanup: Exception) {
                failure.addSuppressed(cleanup)
            }
            throw failure
        }
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        require(offset >= 0 && length >= 0 && offset <= buffer.size - length)
        if (length == 0) return 0
        if (remainingBytes == 0L) return C.RESULT_END_OF_INPUT
        val count = minOf(length.toLong(), remainingBytes ?: Long.MAX_VALUE).toInt()
        val bytes =
            (reader ?: throw IOException("Media reader is closed")).read(positionBytes, count)
        if (bytes.isEmpty()) return C.RESULT_END_OF_INPUT
        bytes.copyInto(buffer, offset)
        positionBytes += bytes.size
        remainingBytes = remainingBytes?.minus(bytes.size)
        bytesTransferred(bytes.size)
        return bytes.size
    }

    override fun getUri() = currentUri

    override fun close() {
        val held = reader
        reader = null
        currentUri = null
        try {
            held?.close()
        } finally {
            if (opened) {
                opened = false
                transferEnded()
            }
        }
    }
}

/** A seekable native extractor source retains one admitted SDK stream across readAt calls. */
internal suspend fun sdkMediaExtractor(input: SdkMediaInput): MediaDataSource {
    return encodedMediaExtractor { input.openReader() }
}

/** Native boundary shared with decoder tests; the supplied reader owns every admission decision. */
internal suspend fun encodedMediaExtractor(
    acquire: suspend () -> EncodedMediaReader
): MediaDataSource {
    val reader = BlockingMediaReader(currentCoroutineContext()[Job])
    var result: MediaDataSource? = null
    try {
        withContext(Dispatchers.IO) {
            reader.open(acquire)
            result =
                object : MediaDataSource() {
                    override fun getSize() = reader.lengthBytes ?: -1L

                    override fun readAt(
                        position: Long,
                        buffer: ByteArray,
                        offset: Int,
                        size: Int,
                    ): Int {
                        require(offset >= 0 && size >= 0 && offset <= buffer.size - size)
                        if (size == 0) return 0
                        val bytes = reader.read(position, size)
                        if (bytes.isEmpty()) return -1
                        bytes.copyInto(buffer, offset)
                        return bytes.size
                    }

                    override fun close() = reader.close()
                }
        }
        currentCoroutineContext().ensureActive()
        return checkNotNull(result)
    } catch (failure: Throwable) {
        try {
            reader.close()
        } catch (cleanup: Exception) {
            failure.addSuppressed(cleanup)
        }
        throw failure
    }
}

/**
 * Coil owns this stream and closes its SDK pin with ImageSource. Fetching is suspend/cancellable;
 * synchronous decoder reads then touch only the admitted representation or staged file.
 */
internal suspend fun sdkMediaStream(input: SdkMediaInput): InputStream =
    encodedMediaStream(input.openReader(streaming = false))

internal fun encodedMediaStream(admitted: EncodedMediaReader): InputStream {
    val reader = BlockingMediaReader()
    try {
        reader.open { admitted }
        return object : InputStream() {
            private var positionBytes = 0L

            override fun read(): Int {
                val single = ByteArray(1)
                return if (read(single) < 0) -1 else single[0].toInt() and 255
            }

            override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
                require(offset >= 0 && length >= 0 && offset <= buffer.size - length)
                if (length == 0) return 0
                val bytes = reader.read(positionBytes, length)
                if (bytes.isEmpty()) return -1
                bytes.copyInto(buffer, offset)
                positionBytes += bytes.size
                return bytes.size
            }

            override fun close() = reader.close()
        }
    } catch (failure: Throwable) {
        try {
            reader.close()
            admitted.close()
        } catch (cleanup: Exception) {
            failure.addSuppressed(cleanup)
        }
        throw failure
    }
}
