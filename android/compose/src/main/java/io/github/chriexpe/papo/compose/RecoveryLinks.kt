package io.github.chriexpe.papo.compose

import java.net.URI

/**
 * A password-recovery link as Android receives it: the backend's single-use token and, when the
 * link names one, the server it belongs to. The hint never chooses the server by itself; the person
 * confirms the server, and the SDK consumes the token through that server's own authentication.
 */
internal data class RecoveryLink(val token: String, val server: String?)

private const val TOKEN_LIMIT_CHARS = 256

/**
 * Reads `https://papo.cyberasilo.online/passwordchange/<token>` or
 * `papo-reset://passwordchange/<token>`, with an optional single `server=` query. Returns null for
 * anything else, including escaped or extra path parts, rather than guessing at them.
 */
internal fun readRecoveryLink(raw: String): RecoveryLink? {
    val link = runCatching { URI(raw.trim()) }.getOrNull() ?: return null
    if (link.rawUserInfo != null || link.rawFragment != null) return null
    val path = link.rawPath.orEmpty()
    val token =
        when {
            link.scheme == "https" &&
                link.host == "papo.cyberasilo.online" &&
                (link.port == -1 || link.port == 443) ->
                path.removePrefix("/passwordchange/").takeIf { path.startsWith("/passwordchange/") }
            link.scheme == "papo-reset" && link.host == "passwordchange" && link.port == -1 ->
                path.removePrefix("/").takeIf { path.startsWith("/") }
            else -> null
        }?.trimEnd('/') ?: return null
    if (
        token.isEmpty() ||
            token.length > TOKEN_LIMIT_CHARS ||
            !token.all { it.isLetterOrDigit() && it.code < 128 || it == '-' || it == '_' }
    )
        return null
    val hints =
        link.rawQuery
            ?.split('&')
            ?.filter { it.startsWith("server=") }
            ?.map { java.net.URLDecoder.decode(it.removePrefix("server="), "UTF-8") }
            .orEmpty()
    if (hints.size > 1) return null
    val server = hints.firstOrNull()
    if (server != null && !plainServerAddress(server)) return null
    return RecoveryLink(token, server)
}

/** An http(s) address with a host and nothing a server address may not carry. */
private fun plainServerAddress(raw: String): Boolean {
    val address = runCatching { URI(raw.trim()) }.getOrNull() ?: return false
    return address.scheme in setOf("http", "https") &&
        !address.host.isNullOrEmpty() &&
        address.rawUserInfo == null &&
        address.rawQuery == null &&
        address.rawFragment == null
}

/**
 * An address as typed: `https://` is added when no scheme is given, as desktop does. Only `://`
 * marks a scheme, so `localhost:8080` stays a host and port.
 */
internal fun withDefaultScheme(typed: String): String {
    val address = typed.trim()
    return if (address.isEmpty() || address.contains("://")) address else "https://$address"
}
