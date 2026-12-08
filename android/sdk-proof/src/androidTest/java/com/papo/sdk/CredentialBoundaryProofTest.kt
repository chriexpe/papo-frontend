package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiCredentialError
import com.papo.sdk.generated.FfiCredentialFailure
import com.papo.sdk.generated.FfiCredentialProof
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiSecretKey
import com.papo.sdk.generated.FfiSecretRead
import com.papo.sdk.generated.FfiSecretStore
import com.papo.sdk.generated.canonicalServerAddress
import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Calls the actual generated foreign trait and SDK SecretStoreBoundary in both directions. */
@RunWith(AndroidJUnit4::class)
class CredentialBoundaryProofTest {
    @Test(timeout = 20000)
    fun canceledForeignMutationStaysUncertainUntilActualPlatformWorkIsFenced() = runBlocking {
        val backend = HeldBackend()
        val platform = AndroidSecretStore(backend)
        val reads = Channel<Unit>(8)
        val callback =
            object : FfiSecretStore {
                override suspend fun read(key: FfiSecretKey): FfiSecretRead {
                    reads.send(Unit)
                    return platform.read(key)
                }

                override suspend fun write(key: FfiSecretKey, value: SecretBytes) {
                    platform.write(key, value)
                }

                override suspend fun delete(key: FfiSecretKey) {
                    platform.delete(key)
                }
            }
        withProof(callback, timeoutMs = 5000uL) { proof ->
            try {
                assertNull(withContext(Dispatchers.IO) { proof.read() })
                reads.receive()
                val write =
                    async(Dispatchers.IO) {
                        runCatching { proof.write(SecretBytes(byteArrayOf(8))) }
                    }
                backend.started.await()
                proof.cancelCurrent()
                assertUncertain(write.await().exceptionOrNull(), FfiCredentialFailure.CANCELED)
                assertTrue(proof.isUncertain())

                val read = async(Dispatchers.IO) { proof.read() }
                reads.receive()
                assertFalse(read.isCompleted)
                assertTrue(proof.isUncertain())
                backend.finish.countDown()
                assertArrayEquals(byteArrayOf(8), read.await()?.copyBytes())
                assertFalse(proof.isUncertain())
                withContext(Dispatchers.IO) { proof.delete() }
                assertNull(withContext(Dispatchers.IO) { proof.read() })
            } finally {
                backend.finish.countDown()
                platform.close()
                platform.awaitClosed()
            }
        }
    }

    @Test(timeout = 20000)
    fun realSdkDeadlineCancelsForeignWaiterWithoutAcknowledgingMutationRollback() = runBlocking {
        val backend = HeldBackend()
        val platform = AndroidSecretStore(backend)
        // The held mutation must hit the real SDK deadline. Empty-read scheduling on a shared
        // emulator is not a latency requirement, so leave room for the generated callback to start.
        withProof(platform, timeoutMs = 2000uL) { proof ->
            try {
                withContext(Dispatchers.IO) { proof.read() }
                val result =
                    async(Dispatchers.IO) {
                        runCatching { proof.write(SecretBytes(byteArrayOf(9))) }
                    }
                backend.started.await()
                assertUncertain(result.await().exceptionOrNull(), FfiCredentialFailure.TIMEOUT)
                assertTrue(proof.isUncertain())
                backend.finish.countDown()
                assertArrayEquals(
                    byteArrayOf(9),
                    withContext(Dispatchers.IO) { proof.read() }?.copyBytes(),
                )
                assertFalse(proof.isUncertain())
            } finally {
                backend.finish.countDown()
                platform.close()
                platform.awaitClosed()
            }
        }
    }

    @Test(timeout = 20000)
    fun generatedReadRecordCannotTreatUnfencedAbsenceAsSuccessfulRemoval() = runBlocking {
        var deletes = 0
        val callback =
            object : FfiSecretStore {
                override suspend fun read(key: FfiSecretKey) = FfiSecretRead(null, settled = false)

                override suspend fun write(key: FfiSecretKey, value: SecretBytes) = Unit

                override suspend fun delete(key: FfiSecretKey) {
                    deletes += 1
                }
            }
        withProof(callback, timeoutMs = 5000uL) { proof ->
            val result = withContext(Dispatchers.IO) { runCatching { proof.delete() } }
            assertUncertain(result.exceptionOrNull(), FfiCredentialFailure.UNFENCED)
            assertTrue(proof.isUncertain())
            assertTrue(deletes == 0)
        }
    }

    private suspend fun withProof(
        store: FfiSecretStore,
        timeoutMs: ULong,
        run: suspend (FfiCredentialProof) -> Unit,
    ) {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val root =
            Files.createTempDirectory(context.cacheDir.toPath(), "sdk-credential-proof-").toFile()
        val server = canonicalServerAddress("https://example.invalid").id
        val key = FfiSecretKey(FfiAccountId(server, "00000000-0000-0000-0000-000000000001"), 1uL)
        val proof =
            withContext(Dispatchers.IO) {
                FfiCredentialProof.open(root.absolutePath, store, key, timeoutMs)
            }
        try {
            run(proof)
        } finally {
            withContext(NonCancellable + Dispatchers.IO) {
                proof.cancelCurrent()
                try {
                    proof.shutdown()
                } finally {
                    proof.close()
                    root.deleteRecursively()
                }
            }
        }
    }

    private fun assertUncertain(failure: Throwable?, expected: FfiCredentialFailure) {
        assertTrue(failure is FfiException.Credential)
        val reason = (failure as FfiException.Credential).reason
        assertTrue(reason is FfiCredentialError.Uncertain)
        assertTrue((reason as FfiCredentialError.Uncertain).reason == expected)
    }

    private class HeldBackend : CredentialBackend {
        val started = CompletableDeferred<Unit>()
        val finish = CountDownLatch(1)
        private var value: ByteArray? = null

        override fun read(key: FfiSecretKey): ByteArray? = value?.copyOf()

        override fun write(key: FfiSecretKey, value: ByteArray) {
            started.complete(Unit)
            finish.await()
            this.value = value.copyOf()
        }

        override fun delete(key: FfiSecretKey) {
            value = null
        }

        override fun close() = Unit
    }
}
