package io.github.chriexpe.papo.compose

import java.net.URI
import java.net.URLDecoder

/**
 * Native deep-link input only. SDK address canonicalization and reset policy remain authoritative.
 */
internal class RecoveryIntent(val token: String, val serverHint: String?) {
    override fun toString(): String = "RecoveryIntent([redacted])"
}

internal sealed class RecoveryInputException : Exception() {
    class InvalidLink : RecoveryInputException()

    class InvalidServer : RecoveryInputException()

    class WrongServer : RecoveryInputException()
}

internal fun isRecoveryIntent(raw: String): Boolean =
    try {
        val link = URI(raw)
        link.scheme == "papo-reset" && link.host == "passwordchange" ||
            link.scheme == "https" &&
                link.host == "papo.cyberasilo.online" &&
                link.path.orEmpty().startsWith("/passwordchange/")
    } catch (_: Exception) {
        false
    }

/** Rejects foreign origins and ambiguous hints before any reset request is admitted. */
internal fun parseRecoveryIntent(raw: String): RecoveryIntent {
    val link =
        try {
            URI(raw.trim())
        } catch (_: Exception) {
            throw RecoveryInputException.InvalidLink()
        }
    if (link.rawUserInfo != null || link.rawFragment != null)
        throw RecoveryInputException.InvalidLink()
    val prefix =
        when {
            link.scheme == "https" &&
                link.host == "papo.cyberasilo.online" &&
                link.port in setOf(-1, 443) -> "/passwordchange/"
            link.scheme == "papo-reset" && link.host == "passwordchange" && link.port == -1 -> "/"
            else -> throw RecoveryInputException.InvalidLink()
        }
    val path = link.rawPath.orEmpty()
    if (!path.startsWith(prefix)) throw RecoveryInputException.InvalidLink()
    val token = path.removePrefix(prefix).trimEnd('/')
    if (
        token.isEmpty() ||
            token.length > 256 ||
            token.any {
                it !in 'a'..'z' && it !in 'A'..'Z' && it !in '0'..'9' && it != '-' && it != '_'
            }
    )
        throw RecoveryInputException.InvalidLink()
    val hints =
        try {
            link.rawQuery.orEmpty().split('&').mapNotNull { entry ->
                val key = URLDecoder.decode(entry.substringBefore('='), "UTF-8")
                if (key == "server") URLDecoder.decode(entry.substringAfter('=', ""), "UTF-8")
                else null
            }
        } catch (_: Exception) {
            throw RecoveryInputException.InvalidLink()
        }
    if (hints.size > 1) throw RecoveryInputException.InvalidLink()
    if (hints.singleOrNull()?.isBlank() == true) throw RecoveryInputException.InvalidServer()
    return RecoveryIntent(token, hints.singleOrNull())
}
