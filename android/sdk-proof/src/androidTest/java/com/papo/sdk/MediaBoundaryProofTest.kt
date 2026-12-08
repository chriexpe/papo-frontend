package com.papo.sdk

import android.net.Uri
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiMediaStream
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiStagingOutcome
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class MediaBoundaryProofTest {
    @Test(timeout = 60000)
    fun coveredEncodedBytesRemainBoundedAfterAccountLogout() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val size = 2 * 1024 * 1024
            val source = proof.mediaSource(FfiProofServer.PRIMARY, size.toUInt())
            val stream = own(session.mediaStream(source)) { it.release() }
            // Admission starts a download; logout preserves covered bytes, not its unread tail.
            // The SDK's paused-reader regression separately requires missing bytes to fail.
            verifyEncodedBytes(stream, size)
            val auth = own(session.auth())
            auth.logout()
            assertTrue(session.isClosed())
            verifyEncodedBytes(stream, size)
            assertTrue(runCatching { session.mediaStream(source) }.isFailure)
            assertTrue(runCatching { stream.read(0uL, 262145u) }.isFailure)
        }
    }

    @Test(timeout = 60000)
    fun realContentUriUsesSdkStagingAndCancellationNeverBecomesSuccessfulEof() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val sourceFile = File(context.cacheDir, "boundary-source.bin")
        try {
            withContext(Dispatchers.IO) {
                sourceFile.outputStream().use { output ->
                    repeat(32) { chunk ->
                        output.write(ByteArray(65536) { ((chunk + it) % 251).toByte() })
                    }
                }
            }
            withProductionProof {
                val session = own(proof.login(FfiProofServer.PRIMARY))
                proof.waitOnline(session)
                val uri = Uri.parse("content://io.github.chriexpe.papo.sdkproof.source/fixture")
                val pending =
                    own(session.stageContent(context.contentResolver, uri)) { it.release() }
                val staged = own(withTimeout(10000) { pending.wait() }) { it.release() }
                assertEquals(2uL * 1024uL * 1024uL, staged.sizeBytes())
                val reader = own(session.openStaged(staged)) { it.release() }
                val sample = withContext(Dispatchers.IO) { reader.read(65536uL, 16u) }
                assertEquals(16, sample.size)
                assertEquals(1.toByte(), sample.first())

                val interrupted = own(session.beginAttachmentInput()) { it.cancel() }
                val failed = own(interrupted.pending()) { it.release() }
                val oversized = runCatching { interrupted.write(ByteArray(65537)) }
                assertTrue(oversized.exceptionOrNull() is FfiException.InvalidInput)
                interrupted.write(byteArrayOf(1, 2, 3))
                interrupted.cancel()
                assertTrue(runCatching { withTimeout(10000) { failed.wait() } }.isFailure)
                assertTrue(failed.outcome() is FfiStagingOutcome.Failed)
            }
        } finally {
            withContext(Dispatchers.IO) { sourceFile.delete() }
        }
    }

    private suspend fun verifyEncodedBytes(stream: FfiMediaStream, size: Int) {
        var offset = 0
        while (offset < size) {
            val chunk = stream.read(offset.toULong(), 65536u)
            assertTrue(chunk.isNotEmpty() && chunk.size <= 65536)
            assertEquals((offset % 251).toByte(), chunk.first())
            assertEquals(((offset + chunk.lastIndex) % 251).toByte(), chunk.last())
            offset += chunk.size
        }
        assertEquals(size, offset)
    }
}
