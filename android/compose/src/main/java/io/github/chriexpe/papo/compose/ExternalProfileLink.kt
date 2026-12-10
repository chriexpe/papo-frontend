package io.github.chriexpe.papo.compose

/** Native external profile-link presentation admits only a public web destination. */
internal fun externalProfileUrl(raw: String): String? = runCatching {
    val uri = java.net.URI(raw)
    raw.takeIf {
        uri.scheme in listOf("http", "https") && !uri.host.isNullOrBlank() && uri.userInfo == null
    }
}
    .getOrNull()

/** Native external-browser eligibility; SDK provider capabilities own embedded navigation. */
internal fun isPublicLink(raw: String): Boolean = runCatching {
    android.net.Uri.parse(raw).let {
        it.scheme in listOf("http", "https") &&
            !it.host.isNullOrBlank() &&
            it.userInfo.isNullOrEmpty()
    }
}
    .getOrDefault(false)
