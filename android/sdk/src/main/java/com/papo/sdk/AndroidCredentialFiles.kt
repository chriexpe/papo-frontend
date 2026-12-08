package com.papo.sdk

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.system.Os
import android.system.OsConstants
import com.papo.sdk.generated.FfiSecretKey
import com.papo.sdk.generated.FfiSecretStoreException
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.io.File
import java.io.FileOutputStream
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.nio.channels.FileLock
import java.nio.channels.OverlappingFileLockException
import java.nio.file.Files
import java.nio.file.NoSuchFileException
import java.nio.file.StandardCopyOption
import java.nio.file.StandardOpenOption
import java.security.KeyStore
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicBoolean
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Private encrypted entries. File replacement, deletion and their durability happen in this
 * process.
 *
 * The Keystore retains only the encryption key; it does not perform detached writes to credential
 * files. A process lock plus the serial executor fences all old mutations, including another store
 * instance. Process death releases the lock only after that process can no longer publish a file.
 */
internal class AndroidCredentialFiles
private constructor(
    private val directory: File,
    /** This owner's entry in [owners], fixed at open so close removes exactly it. */
    private val ownerPath: String,
    private val alias: String,
    private val ownerChannel: FileChannel,
    private val ownerLock: FileLock,
) : CredentialBackend {
    private val closed = AtomicBoolean()
    private val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    override fun read(key: FfiSecretKey): ByteArray? {
        val identity = identity(key)
        val source = entry(identity)
        // No previous process or worker can publish this unfinished write after the owner fence.
        // Clean it before a settled absence lets the SDK finish an uncertain removal without
        // delete.
        if (Files.deleteIfExists(File(directory, source.name + ".pending").toPath())) {
            syncDirectory()
        }
        val encoded =
            try {
                Files.newInputStream(source.toPath()).use { input ->
                    val output = ByteArrayOutputStream()
                    val chunk = ByteArray(8192)
                    while (true) {
                        val count = input.read(chunk)
                        if (count < 0) break
                        if (count > MAX_ENTRY_BYTES - output.size()) {
                            throw FfiSecretStoreException.Failed()
                        }
                        output.write(chunk, 0, count)
                    }
                    output.toByteArray()
                }
            } catch (_: NoSuchFileException) {
                return null
            }
        if (encoded.size < HEADER_BYTES + IV_BYTES + TAG_BYTES) {
            throw FfiSecretStoreException.Failed()
        }
        val buffer = ByteBuffer.wrap(encoded)
        if (buffer.int != FORMAT_VERSION) throw FfiSecretStoreException.Failed()
        val iv = ByteArray(IV_BYTES).also(buffer::get)
        val encrypted = ByteArray(buffer.remaining()).also(buffer::get)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, existingKey(), GCMParameterSpec(TAG_BYTES * 8, iv))
        cipher.updateAAD(identity)
        return cipher.doFinal(encrypted)
    }

    override fun write(key: FfiSecretKey, value: ByteArray) {
        if (value.size > MAX_ENTRY_BYTES - HEADER_BYTES - IV_BYTES - TAG_BYTES) {
            throw FfiSecretStoreException.Failed()
        }
        val identity = identity(key)
        val target = entry(identity)
        val temporary = File(directory, target.name + ".pending")
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, encryptionKey())
        cipher.updateAAD(identity)
        val iv = cipher.iv
        if (iv.size != IV_BYTES) throw FfiSecretStoreException.Failed()
        val encrypted = cipher.doFinal(value)
        try {
            FileOutputStream(temporary).use { output ->
                output.write(ByteBuffer.allocate(HEADER_BYTES).putInt(FORMAT_VERSION).array())
                output.write(iv)
                output.write(encrypted)
                output.fd.sync()
            }
            Files.move(
                temporary.toPath(),
                target.toPath(),
                StandardCopyOption.ATOMIC_MOVE,
                StandardCopyOption.REPLACE_EXISTING,
            )
            syncDirectory()
            syncParentDirectories()
        } finally {
            Files.deleteIfExists(temporary.toPath())
        }
    }

    override fun delete(key: FfiSecretKey) {
        val target = entry(identity(key))
        Files.deleteIfExists(target.toPath())
        Files.deleteIfExists(File(directory, target.name + ".pending").toPath())
        syncDirectory()
    }

    override fun close() {
        if (!closed.compareAndSet(false, true)) return
        try {
            ownerLock.release()
        } finally {
            try {
                ownerChannel.close()
            } finally {
                synchronized(owners) { owners.remove(ownerPath) }
            }
        }
    }

    private fun entry(identity: ByteArray): File = File(directory, digest(identity) + ".entry")

    private fun existingKey(): SecretKey =
        (keyStore.getKey(alias, null) as? SecretKey) ?: throw FfiSecretStoreException.AccessDenied()

    private fun encryptionKey(): SecretKey {
        if (keyStore.containsAlias(alias)) return existingKey()
        // A missing/invalidated key must not silently replace the key for existing credentials.
        val entries = directory.listFiles() ?: throw FfiSecretStoreException.Failed()
        if (entries.any { it.name.endsWith(".entry") }) {
            throw FfiSecretStoreException.AccessDenied()
        }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(
                    alias,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                .setKeySize(256)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setRandomizedEncryptionRequired(true)
                .build()
        )
        return generator.generateKey()
    }

    private fun syncDirectory() {
        syncDirectory(directory)
    }

    private fun syncParentDirectories() {
        val namespace = directory.parentFile ?: throw FfiSecretStoreException.Failed()
        val noBackup = namespace.parentFile ?: throw FfiSecretStoreException.Failed()
        syncDirectory(namespace)
        syncDirectory(noBackup)
    }

    private fun syncDirectory(path: File) {
        // Android's public API has no O_DIRECTORY. Validate the opened descriptor instead;
        // nonblocking open prevents a replaced FIFO from trapping the credential worker.
        val flags =
            OsConstants.O_RDONLY or
                OsConstants.O_CLOEXEC or
                OsConstants.O_NOFOLLOW or
                OsConstants.O_NONBLOCK
        val descriptor = Os.open(path.path, flags, 0)
        try {
            if (!OsConstants.S_ISDIR(Os.fstat(descriptor).st_mode)) {
                throw FfiSecretStoreException.Failed()
            }
            Os.fsync(descriptor)
        } finally {
            Os.close(descriptor)
        }
    }

    companion object {
        private const val FORMAT_VERSION = 1
        private const val HEADER_BYTES = 4
        private const val IV_BYTES = 12
        private const val TAG_BYTES = 16
        // Bounds allocation from corrupt private files; credentials are never media payloads.
        private const val MAX_ENTRY_BYTES = 1024 * 1024

        fun open(
            noBackupDirectory: File,
            packageName: String,
            profileId: String,
        ): AndroidCredentialFiles {
            if (profileId.isEmpty()) throw FfiSecretStoreException.Failed()
            val profile = digest(profileId.toByteArray(Charsets.UTF_8))
            val directory = File(noBackupDirectory, "papo-sdk-credentials-v1/$profile")
            Files.createDirectories(directory.toPath())
            // Refuse a second owner in this process before opening another channel on the lock
            // file: closing any channel on it releases every lock this process holds there.
            val path = directory.canonicalPath
            synchronized(owners) {
                if (!owners.add(path)) throw FfiSecretStoreException.Unavailable()
            }
            try {
                val channel =
                    FileChannel.open(
                        File(directory, "owner.lock").toPath(),
                        StandardOpenOption.CREATE,
                        StandardOpenOption.WRITE,
                    )
                try {
                    val lock =
                        try {
                            channel.tryLock()
                        } catch (_: OverlappingFileLockException) {
                            null
                        } ?: throw FfiSecretStoreException.Unavailable()
                    return AndroidCredentialFiles(
                        directory,
                        path,
                        "$packageName.papo-sdk.credentials.v1.$profile",
                        channel,
                        lock,
                    )
                } catch (failure: Exception) {
                    channel.close()
                    throw failure
                }
            } catch (failure: Exception) {
                synchronized(owners) { owners.remove(path) }
                throw failure
            }
        }

        /** Profile directories this process owns; another process is fenced by the file lock. */
        private val owners = HashSet<String>()

        private fun identity(key: FfiSecretKey): ByteArray {
            val bytes = ByteArrayOutputStream()
            DataOutputStream(bytes).use { output ->
                output.writeInt(FORMAT_VERSION)
                for (part in listOf(key.account.serverId, key.account.userId)) {
                    val encoded = part.toByteArray(Charsets.UTF_8)
                    output.writeInt(encoded.size)
                    output.write(encoded)
                }
                output.writeLong(key.generation.toLong())
            }
            return bytes.toByteArray()
        }

        private fun digest(bytes: ByteArray): String =
            MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") {
                "%02x".format(it)
            }
    }
}
