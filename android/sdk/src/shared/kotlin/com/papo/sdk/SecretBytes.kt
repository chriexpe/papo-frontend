package com.papo.sdk

/**
 * Explicit credential-byte transfer. Ordinary record formatting never reveals its contents.
 *
 * Copies isolate the caller and generated marshaller from later mutation. This container does not
 * promise zeroization of copies retained by the JVM, JNI, or the platform credential provider.
 */
class SecretBytes(bytes: ByteArray) {
    private val bytes = bytes.copyOf()

    /** Returns a private copy for an explicit credential operation. Never log this array. */
    fun copyBytes(): ByteArray = bytes.copyOf()

    override fun toString(): String = "SecretBytes([redacted])"
}
