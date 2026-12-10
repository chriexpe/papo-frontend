package io.github.chriexpe.papo.compose

import java.io.EOFException
import java.io.IOException
import java.io.InterruptedIOException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutionException
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class EncodedMediaReaderTest {
    @Test
    fun boundedReadsRetainTheRequestedOffsetAndCloseExactlyOnce() = runBlocking {
        var calls = 0
        var released = 0
        val size = EncodedMediaReader.MAX_READ_BYTES.toLong() + 9
        val reader =
            EncodedMediaReader(
                size,
                { offset, count ->
                    calls++
                    ByteArray(count.toInt()) { (offset.toInt() + it).toByte() }
                },
            ) {
                released++
            }
        val first = reader.read(3, Int.MAX_VALUE)
        assertEquals(EncodedMediaReader.MAX_READ_BYTES, first.size)
        assertEquals(3.toByte(), first.first())
        assertEquals((2 + first.size).toByte(), first.last())
        assertEquals(6, reader.read(3L + first.size, 100).size)
        assertTrue(reader.read(size, 100).isEmpty())
        assertEquals(2, calls)
        reader.close()
        reader.close()
        assertEquals(1, released)
        assertThrows(IOException::class.java) { runBlocking { reader.read(0, 1) } }
        Unit
    }

    @Test
    fun truncatedKnownSourceFailsWhileAnUnknownSourceCanReachItsEnd() = runBlocking {
        EncodedMediaReader(80, { _, _ -> byteArrayOf() }, {}).use { reader ->
            assertThrows(EOFException::class.java) { runBlocking { reader.read(10, 20) } }
        }
        EncodedMediaReader(null, { _, _ -> byteArrayOf() }, {}).use { reader ->
            assertTrue(reader.read(10, 20).isEmpty())
        }
        EncodedMediaReader(80, { _, count -> ByteArray(count.toInt() + 1) }, {}).use { reader ->
            assertThrows(IOException::class.java) { runBlocking { reader.read(0, 20) } }
        }
        Unit
    }

    @Test
    fun closingNativeReaderCancelsBlockedReadAndReleasesItsOriginalPin() {
        val started = CountDownLatch(1)
        val released = AtomicInteger()
        val executor = Executors.newSingleThreadExecutor()
        val reader = BlockingMediaReader()
        try {
            reader.open {
                EncodedMediaReader(
                    null,
                    { _, _ ->
                        started.countDown()
                        awaitCancellation()
                    },
                ) {
                    released.incrementAndGet()
                }
            }
            val read = executor.submit<ByteArray> { reader.read(0, 64 * 1024) }
            assertTrue("Native read should have started", started.await(2, TimeUnit.SECONDS))
            reader.close()
            val failure =
                assertThrows(ExecutionException::class.java) {
                    read.get(2, TimeUnit.SECONDS)
                }
            assertTrue(failure.cause is InterruptedIOException)
            assertEquals(1, released.get())
            assertThrows(IOException::class.java) { reader.read(0, 1) }
        } finally {
            reader.close()
            executor.shutdownNow()
        }
        assertEquals(1, released.get())
    }
}
