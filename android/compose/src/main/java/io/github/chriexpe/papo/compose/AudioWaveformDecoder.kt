package io.github.chriexpe.papo.compose

import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import com.papo.sdk.generated.FfiWaveformBuilder
import com.papo.sdk.generated.waveformLimits
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext

internal data class AudioWaveform(val levels: FloatArray, val durationMs: Long)

/**
 * Decodes PCM in bounded buffers, including all channels. No microphone permission, playback or
 * platform visualizer is needed to inspect a file.
 */
internal object AudioWaveformDecoder {
    private val decoders = Semaphore(2)
    private val limits by lazy { waveformLimits() }

    suspend fun decode(input: SdkMediaInput): AudioWaveform = decode { extractor ->
        val source = sdkMediaExtractor(input)
        try {
            extractor.setDataSource(source)
            source
        } catch (failure: Throwable) {
            try {
                source.close()
            } catch (cleanup: Exception) {
                failure.addSuppressed(cleanup)
            }
            throw failure
        }
    }

    suspend fun decode(file: File): AudioWaveform = decode {
        it.setDataSource(file.absolutePath)
        null
    }

    /** Bundled local samples keep their descriptor open until this native decode finishes. */
    suspend fun decode(asset: android.content.res.AssetFileDescriptor): AudioWaveform = decode {
        it.setDataSource(asset.fileDescriptor, asset.startOffset, asset.length)
        null
    }

    suspend fun decode(source: android.media.MediaDataSource): AudioWaveform = decode {
        it.setDataSource(source)
        null
    }

    private suspend fun decode(
        configure: suspend (MediaExtractor) -> AutoCloseable?
    ): AudioWaveform = decoders.withPermit {
        withContext(Dispatchers.IO) {
            val extractor = MediaExtractor()
            var codec: MediaCodec? = null
            var started = false
            var reducer: FfiWaveformBuilder? = null
            var reducerChannels = 0
            var frames = 0L
            var ownedSource: AutoCloseable? = null
            try {
                ownedSource = configure(extractor)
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
                require(rate > 0) { ui(R.string.audio_has_no_decoded_samples) }
                var channels = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                val durationUs =
                    if (format.containsKey(MediaFormat.KEY_DURATION))
                        format.getLong(MediaFormat.KEY_DURATION).coerceAtLeast(0)
                    else 0
                if (durationUs / 1000 > limits.maxAheadDurationMs.toLong())
                    throw IOException("Audio exceeds the shared waveform preview duration")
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
                            require(rate > 0) { ui(R.string.audio_has_no_decoded_samples) }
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
                                        if (reducer == null) {
                                            require(channels in 1..65535) {
                                                ui(R.string.invalid_channel_count)
                                            }
                                            reducerChannels = channels
                                            reducer =
                                                FfiWaveformBuilder(
                                                    channels.toUShort(),
                                                    (durationUs
                                                            .takeIf { it > 0 }
                                                            ?.times(rate)
                                                            ?.div(1_000_000))
                                                        ?.toULong(),
                                                )
                                        }
                                        if (reducerChannels != channels)
                                            throw IOException(
                                                "Audio channel format changed during preview"
                                            )
                                        frames +=
                                            addPcm(
                                                buffer,
                                                encoding,
                                                channels,
                                                requireNotNull(reducer),
                                            )
                                        if (
                                            frames * 1000 / rate >
                                                limits.maxAheadDurationMs.toLong()
                                        )
                                            throw IOException(
                                                "Audio exceeds the shared waveform preview duration"
                                            )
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
                check(frames > 0 && rate > 0) { ui(R.string.audio_has_no_decoded_samples) }
                requireNotNull(reducer).finish().use { waveform ->
                    val bars = waveform.bars(limits.audioFileBars.toUInt())
                    AudioWaveform(
                        bars.levels.map { requireNotNull(it) }.toFloatArray(),
                        if (durationUs > 0) durationUs / 1000
                        else (frames * 1000 / rate).coerceAtLeast(1),
                    )
                }
            } finally {
                try {
                    reducer?.use { it.release() }
                } finally {
                    if (started) runCatching { codec?.stop() }
                    try {
                        codec?.release()
                    } finally {
                        try {
                            extractor.release()
                        } finally {
                            ownedSource?.close()
                        }
                    }
                }
            }
        }
    }

    private fun addPcm(
        buffer: ByteBuffer,
        encoding: Int,
        channels: Int,
        reducer: FfiWaveformBuilder,
    ): Long {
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
        var frames = 0L
        val batchSamples = limits.maxBatchSamples.toInt() / channels * channels
        while (buffer.remaining() >= channels * bytes) {
            val count = minOf(buffer.remaining() / bytes / channels * channels, batchSamples)
            val samples = ArrayList<Float>(count)
            repeat(count) {
                samples +=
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
            }
            reducer.push(samples)
            frames += count / channels
        }
        return frames
    }
}
