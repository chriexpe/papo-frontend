package io.github.chriexpe.papo.compose

import android.content.Context
import android.graphics.drawable.Drawable
import coil3.ImageLoader
import coil3.asDrawable
import coil3.decode.DataSource
import coil3.decode.ImageSource
import coil3.fetch.Fetcher
import coil3.fetch.SourceFetchResult
import coil3.gif.AnimatedImageDecoder
import coil3.key.Keyer
import coil3.memory.MemoryCache
import coil3.request.ImageRequest
import coil3.request.Options
import coil3.request.SuccessResult
import java.io.InputStream
import java.security.MessageDigest
import okio.buffer
import okio.source

/**
 * Stable resource identities let the shared decoder find an existing bitmap before doing
 * disk/native work. The image source closes its reader; encoded storage stays with the SDK.
 */
internal class CachedImage(val identity: String, val open: suspend () -> InputStream) {
    override fun equals(other: Any?) = other is CachedImage && identity == other.identity

    override fun hashCode() = identity.hashCode()

    companion object {
        // Temporary for UserProfiles, ExpressionPickers and ServerCommunity. Delete when those
        // remaining legacy callers select their SDK image sources at the final entry switch.
        fun legacyBytes(identity: String, load: suspend () -> ByteArray) =
            CachedImage(identity) { load().inputStream() }
    }
}

/** The key describes decoded presentation only; the captured input remains the retrieval grant. */
internal fun sdkMediaImage(input: SdkMediaInput, revisionKey: String = ""): CachedImage {
    val account = input.session.account()
    val selector =
        when (input) {
            is SdkMediaInput.Source -> input.source.toString()
            is SdkMediaInput.Staged -> "staged/${input.staged.digestHex()}"
        }
    val key =
        MessageDigest.getInstance("SHA-256")
            .digest(
                "${account.serverId}/${account.userId}/${input.session.generation()}/$selector/$revisionKey"
                    .toByteArray(Charsets.UTF_8)
            )
            .joinToString("") { "%02x".format(it) }
    return CachedImage("sdk/$key") { sdkMediaStream(input) }
}

/** The existing editor owns the returned drawable's animation lifetime. */
internal suspend fun sdkMediaDrawable(
    context: Context,
    input: SdkMediaInput,
    pixels: Int,
): Drawable? {
    require(pixels > 0)
    val result =
        MediaImages.loader(context)
            .execute(ImageRequest.Builder(context).data(sdkMediaImage(input)).size(pixels).build())
    return (result as? SuccessResult)?.image?.asDrawable(context.resources)
}

private class CachedImageKeyer : Keyer<CachedImage> {
    override fun key(data: CachedImage, options: Options) = data.identity
}

private class CachedImageFetcher : Fetcher.Factory<CachedImage> {
    override fun create(data: CachedImage, options: Options, imageLoader: ImageLoader) =
        object : Fetcher {
            override suspend fun fetch() =
                SourceFetchResult(
                    ImageSource(data.open().source().buffer(), options.fileSystem),
                    null,
                    DataSource.DISK,
                )
        }
}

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
