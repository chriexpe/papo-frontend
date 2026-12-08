package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiSecretKey
import com.papo.sdk.generated.FfiSecretRead
import com.papo.sdk.generated.FfiSecretStoreException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AndroidSecretStoreTest {
    @Test(timeout = 20000)
    fun keystoreEntriesPreserveFullAccountGenerationIdentityAcrossReopen() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val profileId = "instrumentation-keystore-proof-v1"
        val original = FfiSecretKey(FfiAccountId("server-a", "user-a"), 1uL)
        val nextGeneration = original.copy(generation = 2uL)
        val otherUser = original.copy(account = original.account.copy(userId = "user-b"))
        val otherServer = original.copy(account = original.account.copy(serverId = "server-b"))
        val keys = listOf(original, nextGeneration, otherUser, otherServer)
        var store = AndroidSecretStore.open(context, profileId)
        try {
            keys.forEachIndexed { index, key ->
                store.write(key, SecretBytes(byteArrayOf(index.toByte())))
            }
            keys.forEachIndexed { index, key ->
                val read = store.read(key)
                assertTrue(read.settled)
                assertArrayEquals(byteArrayOf(index.toByte()), read.value?.copyBytes())
            }
            try {
                AndroidSecretStore.open(context, profileId).also {
                    it.close()
                    it.awaitClosed()
                }
                throw AssertionError("credential profile admitted a second owner")
            } catch (_: FfiSecretStoreException.Unavailable) {
                // The old worker's file owner covers every entry, not only a Kotlin instance lock.
            }
            store.close()
            store.awaitClosed()
            store = AndroidSecretStore.open(context, profileId)
            assertArrayEquals(byteArrayOf(0), store.read(original).value?.copyBytes())
            store.delete(original)
            assertNull(store.read(original).value)
            assertArrayEquals(byteArrayOf(1), store.read(nextGeneration).value?.copyBytes())
            assertArrayEquals(byteArrayOf(2), store.read(otherUser).value?.copyBytes())
            assertArrayEquals(byteArrayOf(3), store.read(otherServer).value?.copyBytes())
        } finally {
            keys.forEach { store.delete(it) }
            store.close()
            store.awaitClosed()
        }
    }

    @Test
    fun generatedRecordUsesRedactedCredentialFormatting() {
        val record = FfiSecretRead(SecretBytes(byteArrayOf(23, 42)), settled = true)
        assertTrue(record.toString().contains("[redacted]"))
        assertFalse(record.toString().contains("23"))
        assertFalse(record.toString().contains("42"))
    }
}
