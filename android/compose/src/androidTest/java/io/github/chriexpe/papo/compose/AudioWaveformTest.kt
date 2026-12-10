package io.github.chriexpe.papo.compose

import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.waveformLimits
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.sin
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class AudioWaveformTest {
    private val context
        get() = InstrumentationRegistry.getInstrumentation().targetContext

    private fun wav(silent: Boolean): File {
        val rate = 16000
        val frames = rate * 2
        val bytes = frames * 4
        val b = ByteBuffer.allocate(44 + bytes).order(ByteOrder.LITTLE_ENDIAN)
        b.put("RIFF".toByteArray())
            .putInt(36 + bytes)
            .put("WAVEfmt ".toByteArray())
            .putInt(16)
            .putShort(1)
            .putShort(2)
            .putInt(rate)
            .putInt(rate * 4)
            .putShort(4)
            .putShort(16)
            .put("data".toByteArray())
            .putInt(bytes)
        repeat(frames) { i ->
            val amplitude = if (silent) 0.0 else if (i < rate) .02 else .8
            val sample = (sin(i * 2 * Math.PI * 440 / rate) * amplitude * 32767).toInt().toShort()
            b.putShort(sample)
            b.putShort((-sample).toShort()) // opposite phases must not cancel
        }
        return File.createTempFile("wave-test-", ".wav", context.cacheDir).apply {
            writeBytes(b.array())
        }
    }

    @Test
    fun decoderMeasuresTemporalPeaksAcrossStereoChannels() = runBlocking {
        val file = wav(false)
        try {
            val data = AudioWaveformDecoder.decode(file)
            assertEquals(waveformLimits().audioFileBars.toInt(), data.levels.size)
            assertEquals(2000L, data.durationMs)
            assertTrue(data.levels.all { it.isFinite() && it in 0f..1f })
            assertTrue(data.levels.take(20).average() < .3)
            assertTrue(data.levels.takeLast(20).average() > .8)
        } finally {
            file.delete()
        }
    }

    @Test
    fun silenceStaysSilentAndActualM4aDecodes() = runBlocking {
        val silent = wav(true)
        val aac = File.createTempFile("wave-aac-", ".m4a", context.cacheDir)
        try {
            assertTrue(AudioWaveformDecoder.decode(silent).levels.all { it == 0f })
            context.assets.open("demo/voice-note.m4a").use { input ->
                aac.outputStream().use { input.copyTo(it) }
            }
            val data = AudioWaveformDecoder.decode(aac)
            assertTrue(data.durationMs > 1500)
            assertTrue(data.levels.any { it > .5f })
        } finally {
            silent.delete()
            aac.delete()
        }
    }

    @Test
    fun seekableNativeSourceDecodesWithoutLosingItsReaderLifetime() = runBlocking {
        val file = wav(false)
        var released = 0
        var reads = 0
        try {
            val bytes = file.readBytes()
            val source = encodedMediaExtractor {
                EncodedMediaReader(
                    bytes.size.toLong(),
                    { offset, count ->
                        reads++
                        assertTrue(count <= EncodedMediaReader.MAX_READ_BYTES.toUInt())
                        bytes.copyOfRange(offset.toInt(), offset.toInt() + count.toInt())
                    },
                ) {
                    released++
                }
            }
            val decoded = source.use { AudioWaveformDecoder.decode(it) }
            assertEquals(2000L, decoded.durationMs)
            assertTrue(decoded.levels.take(20).average() < .3)
            assertTrue(decoded.levels.takeLast(20).average() > .8)
            assertTrue(reads > 0)
            assertEquals(1, released)
        } finally {
            file.delete()
        }
    }
}
