package io.github.chriexpe.papo.compose

import android.content.Context
import android.util.LruCache
import com.papo.sdk.generated.waveformLimits
import io.github.chriexpe.papo.core.MediaRequest
import java.io.DataInputStream
import java.io.DataOutputStream
import java.security.MessageDigest
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

// Retained only for CoreRepository's legacy source callers; remove this cache at their E10 cutover.
/**
 * Account-scoped cache with shared work and a maximum of two decoders. A scrolled-away row cancels
 * work unless another row still needs it.
 */
internal class AudioWaveforms(private val context: Context, private val scope: CoroutineScope) {
    private class Work(val result: Deferred<AudioWaveform>, var readers: Int = 0)

    private val lock = Mutex()
    private val jobs = mutableMapOf<String, Work>()
    private val memory = LruCache<String, AudioWaveform>(128)
    private val mediaCache = MediaCache.get(context)

    suspend fun forgetAllMemory() = lock.withLock {
        jobs.values.forEach { it.result.cancel() }
        jobs.clear()
        memory.evictAll()
    }

    suspend fun load(source: MediaRequest): AudioWaveform {
        val key =
            MessageDigest.getInstance("SHA-256")
                .digest(("sdk-v1/" + source.cacheKey).toByteArray())
                .joinToString("") { "%02x".format(it) }
        val work = lock.withLock {
            memory.get(key)?.let {
                return it
            }
            jobs
                .getOrPut(key) {
                    Work(
                        scope.async(Dispatchers.IO) {
                            run {
                                val bytes =
                                    mediaCache.blob(
                                        mediaCache.derivedIdentity(source, "waveform-sdk-v1"),
                                        4096,
                                    ) {
                                        val decoded =
                                            mediaCache.extractorSource(source).use {
                                                AudioWaveformDecoder.decode(it)
                                            }
                                        val output = java.io.ByteArrayOutputStream()
                                        DataOutputStream(output).use { stream ->
                                            stream.writeInt(1)
                                            stream.writeLong(decoded.durationMs)
                                            stream.writeInt(decoded.levels.size)
                                            decoded.levels.forEach(stream::writeFloat)
                                        }
                                        output.toByteArray()
                                    }
                                val result = requireNotNull(read(bytes))
                                lock.withLock { memory.put(key, result) }
                                result
                            }
                        }
                    )
                }
                .also { it.readers++ }
        }
        try {
            return work.result.await()
        } finally {
            withContext(NonCancellable) {
                lock.withLock {
                    work.readers--
                    if (work.readers == 0 && jobs[key] === work) {
                        jobs.remove(key)
                        if (!work.result.isCompleted) work.result.cancel()
                    }
                }
            }
        }
    }

    private fun read(bytes: ByteArray): AudioWaveform? = runCatching {
        DataInputStream(bytes.inputStream()).use { input ->
            require(input.readInt() == 1)
            val duration = input.readLong()
            val count = input.readInt()
            require(duration > 0 && count == waveformLimits().audioFileBars.toInt())
            AudioWaveform(
                FloatArray(count) {
                    input.readFloat().also { require(it.isFinite() && it in 0f..1f) }
                },
                duration,
            )
        }
    }
        .getOrNull()
}
