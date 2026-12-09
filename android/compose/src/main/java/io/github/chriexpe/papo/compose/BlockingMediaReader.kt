package io.github.chriexpe.papo.compose

import java.io.Closeable
import java.io.IOException
import java.io.InterruptedIOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking

/**
 * Bridges the SDK's suspend reads to native decoder threads. No I/O holds the ownership lock;
 * closing can cancel an in-flight open/read before releasing the admitted source.
 */
internal class BlockingMediaReader(parent: Job? = null) : Closeable {
    private val work = SupervisorJob(parent)
    private val ownership = Any()
    private var reader: EncodedMediaReader? = null

    val lengthBytes: Long?
        get() = synchronized(ownership) { reader?.lengthBytes }

    fun open(acquire: suspend () -> EncodedMediaReader) {
        var opened: EncodedMediaReader? = null
        try {
            nativeRead { opened = acquire() }
            synchronized(ownership) {
                if (!work.isActive) throw InterruptedIOException("Media open was cancelled")
                check(reader == null)
                reader = opened
            }
        } catch (failure: Throwable) {
            try {
                opened?.close()
            } catch (cleanup: Exception) {
                failure.addSuppressed(cleanup)
            }
            throw failure
        }
    }

    fun read(offsetBytes: Long, lengthBytes: Int): ByteArray {
        val source =
            synchronized(ownership) { reader } ?: throw IOException("Media reader is closed")
        return nativeRead { source.read(offsetBytes, lengthBytes) }
    }

    private fun <T> nativeRead(block: suspend () -> T): T =
        try {
            runBlocking(work) { block() }
        } catch (failure: CancellationException) {
            throw InterruptedIOException("Media read was cancelled").apply { initCause(failure) }
        } catch (failure: InterruptedException) {
            Thread.currentThread().interrupt()
            throw InterruptedIOException("Media read was interrupted").apply { initCause(failure) }
        } catch (failure: IOException) {
            throw failure
        } catch (failure: Exception) {
            throw IOException("SDK media is unavailable", failure)
        }

    override fun close() {
        work.cancel()
        val held = synchronized(ownership) { reader.also { reader = null } }
        held?.close()
    }
}
