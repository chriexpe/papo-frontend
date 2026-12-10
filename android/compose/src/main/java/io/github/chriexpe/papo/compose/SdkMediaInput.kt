package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiStagedAttachment
import java.io.Closeable
import java.io.EOFException
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

/** An original SDK capability for a native decoder; it owns no encoded cache or transport. */
internal sealed interface SdkMediaInput {
    val owner: SdkSessionOwner
    val session: FfiSession
        get() = owner.session

    val identity: SdkMediaIdentity

    data class Source(
        override val owner: SdkSessionOwner,
        val source: FfiMediaSource,
        override val identity: SdkMediaIdentity = captureMediaIdentity(owner),
    ) : SdkMediaInput {
        init {
            check(identity.owner === owner)
        }
    }

    data class Staged(
        override val owner: SdkSessionOwner,
        val staged: FfiStagedAttachment,
        override val identity: SdkMediaIdentity = captureMediaIdentity(owner),
        val digest: String? = if (owner.isRetiring) null else staged.digestHex(),
    ) : SdkMediaInput {
        init {
            check(identity.owner === owner)
        }
    }
}

/** Immutable decoded-image identity captured before asynchronous decoder work is scheduled. */
internal data class SdkMediaIdentity(
    val owner: SdkSessionOwner,
    val account: FfiAccountId,
    val generation: ULong?,
)

/**
 * Called from the native owner or one of its jobs; later manifest callbacks preserve this stamp.
 */
private fun captureMediaIdentity(owner: SdkSessionOwner): SdkMediaIdentity {
    return SdkMediaIdentity(
        owner,
        owner.account,
        if (owner.isRetiring) null else owner.session.generation(),
    )
}

/**
 * One admitted native read lifetime. It keeps already-admitted bytes/streams readable without
 * looking up a replacement session. Every foreign read is bounded to the existing FFI limit.
 */
internal class EncodedMediaReader(
    val lengthBytes: Long?,
    private val readChunk: suspend (offsetBytes: ULong, lengthBytes: UInt) -> ByteArray,
    private val release: () -> Unit,
) : Closeable {
    private val closed = AtomicBoolean()

    suspend fun read(offsetBytes: Long, lengthBytes: Int): ByteArray {
        require(offsetBytes >= 0 && lengthBytes >= 0)
        if (closed.get()) throw IOException("Media reader is closed")
        if (lengthBytes == 0 || this.lengthBytes?.let { offsetBytes >= it } == true)
            return byteArrayOf()
        val count =
            minOf(
                    lengthBytes.toLong(),
                    MAX_READ_BYTES.toLong(),
                    this.lengthBytes?.minus(offsetBytes) ?: Long.MAX_VALUE,
                )
                .toInt()
        val bytes = readChunk(offsetBytes.toULong(), count.toUInt())
        if (bytes.size > count) throw IOException("Media reader exceeded its requested range")
        if (bytes.isEmpty() && this.lengthBytes != null)
            throw EOFException("Media ended before its declared length")
        return bytes
    }

    override fun close() {
        if (closed.compareAndSet(false, true)) release()
    }

    companion object {
        const val MAX_READ_BYTES = 256 * 1024
    }
}

/**
 * Opening captures a new SDK admission; native readers retain their own pins after this returns.
 */
internal suspend fun SdkMediaInput.openReader(streaming: Boolean = true): EncodedMediaReader {
    var opened: EncodedMediaReader? = null
    // A late decoder callback cannot enter a closed foreign session. The owner's close joins
    // this admission before closing that wrapper; the resulting SDK pin owns later reads.
    val admission =
        owner.coroutineScope.async(Dispatchers.IO) {
            currentCoroutineContext().ensureActive()
            if (owner.isRetiring) throw CancellationException("The media owner is retiring")
            opened =
                when (this@openReader) {
                    is SdkMediaInput.Source -> openSourceReader(streaming)
                    is SdkMediaInput.Staged -> {
                        val length = staged.sizeBytes().nativeLength()
                        val reader = session.openStaged(staged)
                        EncodedMediaReader(
                            length,
                            { offset, count -> reader.read(offset, count) },
                        ) {
                            reader.use { it.release() }
                        }
                    }
                }
        }
    try {
        admission.await()
        currentCoroutineContext().ensureActive()
        return checkNotNull(opened)
    } catch (failure: Throwable) {
        withContext(NonCancellable) { admission.cancelAndJoin() }
        try {
            opened?.close()
        } catch (cleanup: Exception) {
            failure.addSuppressed(cleanup)
        }
        throw failure
    }
}

private suspend fun SdkMediaInput.Source.openSourceReader(streaming: Boolean): EncodedMediaReader =
    if (
        streaming &&
            (source is FfiMediaSource.Blob ||
                source is FfiMediaSource.Attachment ||
                source is FfiMediaSource.EmbedVideo)
    ) {
        val stream = session.mediaStream(source)
        try {
            EncodedMediaReader(
                stream.totalBytes()?.nativeLength(),
                { offset, count -> stream.read(offset, count) },
            ) {
                stream.use { it.release() }
            }
        } catch (failure: Exception) {
            runCatching { stream.use { it.release() } }
                .exceptionOrNull()
                ?.let(failure::addSuppressed)
            throw failure
        }
    } else {
        val bytes = session.mediaFetch(source)
        try {
            EncodedMediaReader(
                bytes.info().lengthBytes.nativeLength(),
                { offset, count -> bytes.read(offset, count) },
            ) {
                bytes.use { it.release() }
            }
        } catch (failure: Exception) {
            runCatching { bytes.use { it.release() } }
                .exceptionOrNull()
                ?.let(failure::addSuppressed)
            throw failure
        }
    }

private fun ULong.nativeLength(): Long {
    if (this > Long.MAX_VALUE.toULong()) throw IOException("Media length is outside native limits")
    return toLong()
}
