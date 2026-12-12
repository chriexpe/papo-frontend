package io.github.chriexpe.papo.compose

import android.content.Context
import coil3.ImageLoader
import coil3.decode.DataSource
import coil3.decode.ImageSource
import coil3.fetch.Fetcher
import coil3.fetch.SourceFetchResult
import coil3.gif.AnimatedImageDecoder
import coil3.key.Keyer
import coil3.memory.MemoryCache
import coil3.request.Options
import com.papo.sdk.generated.FfiMediaBytes
import okio.buffer
import okio.source

/**
 * Stable resource identities let the shared decoder find an existing bitmap before doing
 * disk/native work. Encoded bytes stay in the SDK media store.
 */
internal class CachedImage(val identity: String, val load: suspend () -> ByteArray) {
    override fun equals(other: Any?) = other is CachedImage && identity == other.identity

    override fun hashCode() = identity.hashCode()
}

private class CachedImageKeyer : Keyer<CachedImage> {
    override fun key(data: CachedImage, options: Options) = data.identity
}

private class CachedImageFetcher : Fetcher.Factory<CachedImage> {
    override fun create(data: CachedImage, options: Options, imageLoader: ImageLoader) =
        object : Fetcher {
            override suspend fun fetch() =
                SourceFetchResult(
                    // Keep the encoded byte array without duplicating it into an Okio Buffer.
                    ImageSource(data.load().inputStream().source().buffer(), options.fileSystem),
                    null,
                    DataSource.DISK,
                )
        }
}

private class SdkImageKeyer : Keyer<SdkMedia> {
    override fun key(data: SdkMedia, options: Options) = data.identity
}

private class SdkImageFetcher : Fetcher.Factory<SdkMedia> {
    override fun create(data: SdkMedia, options: Options, imageLoader: ImageLoader) =
        object : Fetcher {
            override suspend fun fetch(): SourceFetchResult {
                val media = data.scope.session.mediaFetch(data.source)
                val info = media.info()
                return SourceFetchResult(
                    ImageSource(
                        SdkMediaSource(media, info.lengthBytes).buffer(),
                        options.fileSystem,
                    ),
                    info.contentType,
                    DataSource.DISK,
                )
            }
        }
}

/**
 * Numbers a composition's view of mutable pictures. The decoded cache lives as long as the process,
 * so a picture identity that restarts at zero with each screen could meet an older picture cached
 * under the same words; every screen takes a new number.
 */
internal object PictureIncarnations {
    private val last = java.util.concurrent.atomic.AtomicLong()

    fun next(): Long = last.incrementAndGet()
}

/** Reads an SDK media representation in bounded chunks; closing releases the SDK read. */
private class SdkMediaSource(private val media: FfiMediaBytes, private val length: ULong) :
    okio.Source {
    private var offset = 0uL
    private var closed = false

    override fun read(sink: okio.Buffer, byteCount: Long): Long {
        if (offset >= length) return -1
        val wanted = minOf(byteCount.toULong(), length - offset, READ_CHUNK_BYTES.toULong())
        val chunk = media.read(offset, wanted.toUInt())
        if (chunk.isEmpty()) return -1
        sink.write(chunk)
        offset += chunk.size.toULong()
        return chunk.size.toLong()
    }

    override fun timeout() = okio.Timeout.NONE

    override fun close() {
        if (closed) return
        closed = true
        media.release()
        media.close()
    }
}

private const val READ_CHUNK_BYTES = 256 * 1024

/**
 * One decoder and a bounded cache for shareable, immutable bitmaps. Coil never caches non-shareable
 * animated drawables, so their clocks remain independent.
 */
internal object MediaImages {
    @Volatile private var shared: ImageLoader? = null

    @Synchronized
    fun loader(context: Context): ImageLoader =
        shared
            ?: ImageLoader.Builder(context.applicationContext)
                .components {
                    add(CachedImageKeyer())
                    add(CachedImageFetcher())
                    add(SdkImageKeyer())
                    add(SdkImageFetcher())
                    add(AnimatedImageDecoder.Factory())
                }
                .memoryCache {
                    MemoryCache.Builder()
                        .maxSizeBytes(24L * 1024 * 1024)
                        .weakReferencesEnabled(false)
                        .build()
                }
                .diskCache(null)
                .build()
                .also { shared = it }
}
