package com.papo.sdk

import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.FfiProductionProof
import com.papo.sdk.generated.FfiProofConfig
import com.papo.sdk.generated.FfiSecretKey
import com.papo.sdk.generated.FfiSecretRead
import com.papo.sdk.generated.FfiSecretStore
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext

/** Platform-only fixture storage. The real SDK allocates keys and owns renewal/uncertainty. */
internal class ProofSecrets : FfiSecretStore {
    private val values = mutableMapOf<FfiSecretKey, SecretBytes>()
    val reads = AtomicLong()
    val writes = AtomicLong()
    val deletes = AtomicLong()
    val callbackThreads = ConcurrentHashMap.newKeySet<Long>()

    override suspend fun read(key: FfiSecretKey): FfiSecretRead = synchronized(values) {
        callbackThreads.add(Thread.currentThread().id)
        reads.incrementAndGet()
        FfiSecretRead(values[key]?.let { SecretBytes(it.copyBytes()) }, settled = true)
    }

    override suspend fun write(key: FfiSecretKey, value: SecretBytes) {
        synchronized(values) {
            callbackThreads.add(Thread.currentThread().id)
            writes.incrementAndGet()
            values[key] = SecretBytes(value.copyBytes())
        }
    }

    override suspend fun delete(key: FfiSecretKey) {
        synchronized(values) {
            callbackThreads.add(Thread.currentThread().id)
            deletes.incrementAndGet()
            values.remove(key)
        }
    }
}

/** Deterministic native ownership for tests; no object or fake transport replaces production FFI. */
internal class ProductionProofScope(
    val proof: FfiProductionProof,
    val secrets: ProofSecrets,
) {
    var client: FfiClient = proof.client()
        private set
    private val owned = mutableListOf<() -> Unit>()

    fun <Value : AutoCloseable> own(value: Value, retire: (Value) -> Unit = {}): Value {
        synchronized(owned) {
            owned.add {
                try {
                    retire(value)
                } finally {
                    value.close()
                }
            }
        }
        return value
    }

    fun retireChildren() {
        val actions = synchronized(owned) { owned.toList().asReversed().also { owned.clear() } }
        var first: Throwable? = null
        for (action in actions) {
            try {
                action()
            } catch (failure: Throwable) {
                if (first == null) first = failure else first.addSuppressed(failure)
            }
        }
        first?.let { throw it }
    }

    suspend fun reopenClient(beforeOpen: suspend () -> Unit = {}): FfiClient = withContext(Dispatchers.IO) {
        retireChildren()
        client.shutdown()
        client.close()
        beforeOpen()
        proof.reopenClient().also { client = it }
    }

    suspend fun finish() = withContext(NonCancellable + Dispatchers.IO) {
        try {
            retireChildren()
        } finally {
            client.close()
            try {
                proof.shutdown()
            } finally {
                proof.close()
            }
        }
    }
}

internal suspend fun <Value> withProductionProof(
    config: FfiProofConfig = FfiProofConfig(messagesPerChannel = 32u, members = 16u, channels = 4u),
    block: suspend ProductionProofScope.() -> Value,
): Value {
    val secrets = ProofSecrets()
    var opened: FfiProductionProof? = null
    try {
        val directory = InstrumentationRegistry.getInstrumentation().targetContext.cacheDir.absolutePath
        withContext(Dispatchers.IO) { opened = FfiProductionProof.open(directory, config, secrets) }
        val scope = ProductionProofScope(checkNotNull(opened), secrets)
        opened = null
        try {
            return scope.block()
        } finally {
            scope.finish()
        }
    } finally {
        // Cover cancellation during dispatch back from the synchronous native constructor.
        withContext(NonCancellable + Dispatchers.IO) {
            opened?.let {
                try {
                    it.shutdown()
                } finally {
                    it.close()
                }
            }
        }
    }
}
