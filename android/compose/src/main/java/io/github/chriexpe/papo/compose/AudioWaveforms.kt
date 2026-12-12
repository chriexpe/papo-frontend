package io.github.chriexpe.papo.compose

import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.util.LruCache
import com.papo.sdk.generated.FfiWaveformBuilder
import com.papo.sdk.generated.waveformLimits
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.sqrt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext

internal data class AudioWaveform(val levels: FloatArray, val durationMs: Long)

/**
 * Decodes PCM in bounded buffers, including all channels. No microphone permission, playback or
 * platform visualizer is needed to inspect a file.
 */
internal object AudioWaveformDecoder {
    suspend fun decode(file: File): AudioWaveform = decode { it.setDataSource(file.absolutePath) }

    suspend fun decode(source: android.media.MediaDataSource): AudioWaveform = decode {
        it.setDataSource(source)
    }

    private suspend fun decode(configure: (MediaExtractor) -> Unit): AudioWaveform =
        withContext(Dispatchers.IO) {
            val extractor = MediaExtractor()
            var codec: MediaCodec? = null
            var shared: RmsBlocks? = null
            var started = false
            try {
                configure(extractor)
                val track =
                    (0 until extractor.trackCount).firstOrNull {
                        extractor
                            .getTrackFormat(it)
                            .getString(MediaFormat.KEY_MIME)
                            ?.startsWith("audio/") == true
                    } ?: throw IOException(ui(R.string.no_audio_track))
                extractor.selectTrack(track)
                val format = extractor.getTrackFormat(track)
                var rate = format.getInteger(MediaFormat.KEY_SAMPLE_RATE)
                var channels = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                val durationUs =
                    if (format.containsKey(MediaFormat.KEY_DURATION))
                        format.getLong(MediaFormat.KEY_DURATION).coerceAtLeast(0)
                    else 0
                val reducer = RmsBlocks(durationUs * rate / 1_000_000).also { shared = it }
                val decoder =
                    MediaCodec.createDecoderByType(
                        requireNotNull(format.getString(MediaFormat.KEY_MIME))
                    )
                codec = decoder
                format.setInteger(MediaFormat.KEY_PCM_ENCODING, AudioFormat.ENCODING_PCM_16BIT)
                decoder.configure(format, null, null, 0)
                decoder.start()
                started = true
                var encoding = AudioFormat.ENCODING_PCM_16BIT
                var inputEnded = false
                var outputEnded = false
                val info = MediaCodec.BufferInfo()
                var lastProgress = android.os.SystemClock.elapsedRealtime()
                while (!outputEnded) {
                    currentCoroutineContext().ensureActive()
                    if (!inputEnded) {
                        val index = decoder.dequeueInputBuffer(10_000)
                        if (index >= 0) {
                            val input = requireNotNull(decoder.getInputBuffer(index))
                            val length = extractor.readSampleData(input, 0)
                            if (length < 0) {
                                decoder.queueInputBuffer(
                                    index,
                                    0,
                                    0,
                                    0,
                                    MediaCodec.BUFFER_FLAG_END_OF_STREAM,
                                )
                                inputEnded = true
                            } else {
                                decoder.queueInputBuffer(
                                    index,
                                    0,
                                    length,
                                    extractor.sampleTime.coerceAtLeast(0),
                                    0,
                                )
                                extractor.advance()
                            }
                            lastProgress = android.os.SystemClock.elapsedRealtime()
                        }
                    }
                    when (val index = decoder.dequeueOutputBuffer(info, 10_000)) {
                        MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                            val output = decoder.outputFormat
                            rate = output.getInteger(MediaFormat.KEY_SAMPLE_RATE)
                            channels = output.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                            encoding =
                                if (output.containsKey(MediaFormat.KEY_PCM_ENCODING))
                                    output.getInteger(MediaFormat.KEY_PCM_ENCODING)
                                else AudioFormat.ENCODING_PCM_16BIT
                        }
                        else ->
                            if (index >= 0) {
                                try {
                                    if (
                                        info.size > 0 &&
                                            info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0
                                    ) {
                                        val buffer =
                                            requireNotNull(decoder.getOutputBuffer(index))
                                                .duplicate()
                                                .order(ByteOrder.LITTLE_ENDIAN)
                                        buffer.position(info.offset)
                                        buffer.limit(info.offset + info.size)
                                        addPcm(buffer, encoding, channels, reducer)
                                    }
                                    outputEnded =
                                        info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                                    lastProgress = android.os.SystemClock.elapsedRealtime()
                                } finally {
                                    decoder.releaseOutputBuffer(index, false)
                                }
                            }
                    }
                    if (android.os.SystemClock.elapsedRealtime() - lastProgress > 10_000)
                        throw IOException(ui(R.string.audio_decoder_stalled))
                }
                check(reducer.frames > 0 && rate > 0) { ui(R.string.audio_has_no_decoded_samples) }
                AudioWaveform(
                    reducer.finish(WAVEFORM_BARS),
                    if (durationUs > 0) durationUs / 1000
                    else (reducer.frames * 1000 / rate).coerceAtLeast(1L),
                )
            } finally {
                shared?.release()
                if (started) runCatching { codec?.stop() }
                try {
                    codec?.release()
                } finally {
                    extractor.release()
                }
            }
        }

    private fun addPcm(buffer: ByteBuffer, encoding: Int, channels: Int, reducer: RmsBlocks) {
        require(channels > 0) { ui(R.string.invalid_channel_count) }
        val bytes =
            when (encoding) {
                AudioFormat.ENCODING_PCM_8BIT -> 1
                AudioFormat.ENCODING_PCM_16BIT -> 2
                AudioFormat.ENCODING_PCM_24BIT_PACKED -> 3
                AudioFormat.ENCODING_PCM_FLOAT,
                AudioFormat.ENCODING_PCM_32BIT -> 4
                else -> throw IOException(ui(R.string.unsupported_pcm_encoding))
            }
        while (buffer.remaining() >= channels * bytes) {
            var squares = 0f
            repeat(channels) {
                val sample =
                    when (encoding) {
                        AudioFormat.ENCODING_PCM_8BIT ->
                            ((buffer.get().toInt() and 255) - 128) / 128f
                        AudioFormat.ENCODING_PCM_16BIT -> buffer.short / 32768f
                        AudioFormat.ENCODING_PCM_FLOAT -> buffer.float
                        AudioFormat.ENCODING_PCM_32BIT -> buffer.int / 2147483648f
                        else -> {
                            val value =
                                (buffer.get().toInt() and 255) or
                                    ((buffer.get().toInt() and 255) shl 8) or
                                    (buffer.get().toInt() shl 16)
                            value / 8388608f
                        }
                    }
                if (sample.isFinite()) {
                    val clipped = sample.coerceIn(-1f, 1f)
                    squares += clipped * clipped
                }
            }
            reducer.add(squares / channels)
        }
    }
}

/** Bars an audio player draws, as before. */
private const val WAVEFORM_BARS = 96

/** Frames combined into one value before it crosses into the SDK. */
private const val FRAMES_PER_VALUE = 64

/** Values sent to the SDK in one call. */
private const val VALUES_PER_PUSH = 4096

/**
 * Feeds the SDK's shared waveform reduction (RMS over every channel, design §14.5), so every client
 * draws the same bars from the same audio. Each block of [FRAMES_PER_VALUE] frames crosses as the
 * RMS of its samples: the SDK's RMS over those values equals its RMS over the frames to within one
 * block, and the boundary carries 1/64 of the samples.
 */
internal class RmsBlocks(expectedFrames: Long) {
    private val builder =
        FfiWaveformBuilder(1u, (expectedFrames / FRAMES_PER_VALUE).takeIf { it > 0 }?.toULong())
    private val batchLimit =
        minOf(VALUES_PER_PUSH.toLong(), waveformLimits().maxBatchSamples.toLong())
            .toInt()
            .coerceAtLeast(1)
    private val batch = ArrayList<Float>(batchLimit)
    private var blockSquares = 0.0
    private var blockFrames = 0
    private var finished = false
    var frames = 0L
        private set

    /** One frame, as the mean of its channels' squared samples. */
    fun add(meanSquare: Float) {
        blockSquares += meanSquare
        blockFrames++
        frames++
        if (blockFrames == FRAMES_PER_VALUE) endBlock()
    }

    private fun endBlock() {
        if (blockFrames == 0) return
        batch.add(sqrt(blockSquares / blockFrames).toFloat())
        blockSquares = 0.0
        blockFrames = 0
        if (batch.size >= batchLimit) push()
    }

    private fun push() {
        if (batch.isEmpty()) return
        builder.push(batch.toList())
        batch.clear()
    }

    /** The finished bars, 0 to 1 each. */
    fun finish(bars: Int): FloatArray {
        endBlock()
        push()
        finished = true
        val levels = builder.finish().bars(bars.toUInt()).levels
        return FloatArray(bars) { levels.getOrNull(it) ?: 0f }
    }

    /** Abandons an unfinished reduction; after [finish] it does nothing. */
    fun release() {
        if (!finished) builder.release()
        builder.close()
    }
}

/**
 * Waveforms of received audio, decoded at most two at a time with shared work. A scrolled-away row
 * cancels work unless another row still needs it. Finished waveforms stay in memory, keyed by the
 * media's identity.
 */
internal object AudioWaveforms {
    private class Work(val result: Deferred<AudioWaveform>, var readers: Int = 0)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lock = Mutex()
    private val jobs = mutableMapOf<String, Work>()
    private val memory = LruCache<String, AudioWaveform>(128)
    private val decoders = Semaphore(2)

    suspend fun load(media: SdkMedia): AudioWaveform {
        val key = media.identity
        val work = lock.withLock {
            memory.get(key)?.let {
                return it
            }
            jobs
                .getOrPut(key) {
                    Work(
                        scope.async {
                            decoders.withPermit {
                                val result =
                                    SdkExtractorSource.open(media).use {
                                        AudioWaveformDecoder.decode(it)
                                    }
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
}
