package com.papo.sdk

import android.content.Context
import com.papo.sdk.generated.FfiSecretKey
import com.papo.sdk.generated.FfiSecretRead
import com.papo.sdk.generated.FfiSecretStore
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext

/**
 * Android Keystore encryption with private, generation-qualified entries and an ordered read fence.
 *
 * The SDK owns authentication, renewal, credential generations and unknown outcomes. This adapter
 * owns only OS work. It keeps no Activity, ViewModel or Context reference. Close it after the SDK
 * client has finished shutdown, then await actual closure before opening the same profile again.
 */
class AndroidSecretStore internal constructor(private val files: CredentialBackend) :
    FfiSecretStore, AutoCloseable {
    private val executor = CredentialExecutor(files::close)

    override suspend fun read(key: FfiSecretKey): FfiSecretRead = executor.execute {
        FfiSecretRead(files.read(key)?.let(::SecretBytes), settled = true)
    }

    override suspend fun write(key: FfiSecretKey, value: SecretBytes) {
        executor.execute {
            val bytes = value.copyBytes()
            try {
                files.write(key, bytes)
            } finally {
                bytes.fill(0)
            }
        }
    }

    override suspend fun delete(key: FfiSecretKey) {
        executor.execute { files.delete(key) }
    }

    /** Rejects new work and lets accepted platform operations finish. Does not claim a drain. */
    override fun close() {
        executor.stop()
    }

    /** Completes only after the worker ends and releases its exclusive credential-file owner. */
    suspend fun awaitClosed() {
        executor.awaitStopped()
    }

    companion object {
        /**
         * Opens a no-backup credential namespace for the stable SDK profile identifier.
         *
         * The SDK data-root identity is a suitable identifier. It must stay unchanged across app
         * starts. A second owner is refused while older operations for that profile can still run.
         */
        suspend fun open(context: Context, profileId: String): AndroidSecretStore {
            var opened: AndroidSecretStore? = null
            try {
                withContext(Dispatchers.IO) {
                    val backend =
                        AndroidCredentialFiles.open(
                            context.applicationContext.noBackupFilesDir,
                            context.applicationContext.packageName,
                            profileId,
                        )
                    try {
                        opened = AndroidSecretStore(backend)
                    } catch (failure: Exception) {
                        backend.close()
                        throw failure
                    }
                }
                return checkNotNull(opened)
            } catch (failure: Exception) {
                // withContext may discard a successfully opened resource when the waiting caller
                // is canceled during dispatch back. Retain it here until the owner lock is
                // released.
                withContext(NonCancellable + Dispatchers.IO) {
                    opened?.let {
                        it.close()
                        it.awaitClosed()
                    }
                }
                if (failure is CancellationException) throw failure
                throw credentialFailure(failure)
            }
        }
    }
}

/** Synchronous OS work; accessed only by the store's serial worker. */
internal interface CredentialBackend : AutoCloseable {
    fun read(key: FfiSecretKey): ByteArray?

    fun write(key: FfiSecretKey, value: ByteArray)

    fun delete(key: FfiSecretKey)
}
