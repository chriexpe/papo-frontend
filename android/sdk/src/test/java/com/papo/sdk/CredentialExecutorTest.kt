package com.papo.sdk

import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiSecretKey
import com.papo.sdk.generated.FfiSecretStoreException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CredentialExecutorTest {
    private val key = FfiSecretKey(FfiAccountId("fixture-server", "fixture-user"), 1uL)

    @Test(timeout = 10000)
    fun canceledRunningMutationIsFencedBeforeReadAndOwnerRelease() = runBlocking {
        val backend = HeldBackend()
        val store = AndroidSecretStore(backend)
        val write =
            async(start = CoroutineStart.UNDISPATCHED) {
                store.write(key, SecretBytes(byteArrayOf(7)))
            }
        try {
            backend.started.await()
            write.cancelAndJoin()
            val read = async(start = CoroutineStart.UNDISPATCHED) { store.read(key) }
            store.close()
            val closed = async(start = CoroutineStart.UNDISPATCHED) { store.awaitClosed() }
            assertFalse(read.isCompleted)
            assertFalse(closed.isCompleted)
            assertFalse(backend.closed.get())

            backend.finish.countDown()
            val observation = read.await()
            assertTrue(observation.settled)
            assertArrayEquals(byteArrayOf(7), observation.value?.copyBytes())
            closed.await()
            assertTrue(backend.closed.get())
        } finally {
            backend.finish.countDown()
            store.close()
            store.awaitClosed()
        }
    }

    @Test(timeout = 10000)
    fun canceledQueuedMutationCannotReappearAfterFencedRead() = runBlocking {
        val backend = HeldBackend()
        val store = AndroidSecretStore(backend)
        try {
            val first = async { store.write(key, SecretBytes(byteArrayOf(1))) }
            backend.started.await()
            val abandoned =
                async(start = CoroutineStart.UNDISPATCHED) {
                    store.write(key, SecretBytes(byteArrayOf(2)))
                }
            abandoned.cancelAndJoin()
            backend.finish.countDown()
            first.await()
            assertArrayEquals(byteArrayOf(1), store.read(key).value?.copyBytes())
        } finally {
            backend.finish.countDown()
            store.close()
            store.awaitClosed()
        }
    }

    @Test(timeout = 10000)
    fun fullPlatformQueueRefusesAdmissionWithoutBlockingTheCaller() = runBlocking {
        val started = CompletableDeferred<Unit>()
        val finish = CountDownLatch(1)
        val executor = CredentialExecutor(onStopped = {}, queueCapacity = 1)
        try {
            val first = async {
                executor.execute {
                    started.complete(Unit)
                    finish.await()
                }
            }
            started.await()
            val queued = async(start = CoroutineStart.UNDISPATCHED) { executor.execute {} }
            try {
                executor.execute {}
                throw AssertionError("full queue admitted another request")
            } catch (_: FfiSecretStoreException.Unavailable) {
                assertFalse(queued.isCompleted)
            }
            finish.countDown()
            first.await()
            queued.await()
        } finally {
            finish.countDown()
            executor.stop()
            executor.awaitStopped()
        }
    }

    @Test
    fun credentialFormattingAndCallerMutationCannotExposeOrReplaceStoredBytes() {
        val source = byteArrayOf(23, 42)
        val secret = SecretBytes(source)
        source.fill(0)
        val exposed = secret.copyBytes()
        exposed.fill(0)
        assertArrayEquals(byteArrayOf(23, 42), secret.copyBytes())
        assertTrue(secret.toString().contains("[redacted]"))
        assertFalse(secret.toString().contains("23"))
        val failure = credentialFailure(IllegalStateException("private platform detail"))
        assertTrue(failure is FfiSecretStoreException.Failed)
        assertFalse(failure.toString().contains("private platform detail"))
    }

    private class HeldBackend : CredentialBackend {
        val started = CompletableDeferred<Unit>()
        val finish = CountDownLatch(1)
        val closed = AtomicBoolean(false)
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

        override fun close() {
            closed.set(true)
        }
    }
}
