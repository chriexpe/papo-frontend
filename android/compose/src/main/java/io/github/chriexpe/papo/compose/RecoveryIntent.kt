package io.github.chriexpe.papo.compose

/** Android launch routing only; recognizing this intent never authorizes a password reset. */
internal fun isRecoveryIntent(raw: String): Boolean = runCatching {
    val uri = android.net.Uri.parse(raw)
    uri.scheme == "papo-reset" && uri.host == "passwordchange" ||
        uri.scheme == "https" &&
            uri.host == "papo.cyberasilo.online" &&
            uri.path.orEmpty().startsWith("/passwordchange/")
}
    .getOrDefault(false)
