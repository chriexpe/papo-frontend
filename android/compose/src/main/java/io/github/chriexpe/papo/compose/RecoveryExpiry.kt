package io.github.chriexpe.papo.compose

/** Native localized expiry text; the SDK owns the receipt and its validity. */
internal fun recoveryExpiry(raw: String): String = runCatching {
    java.time.OffsetDateTime.parse(raw)
        .atZoneSameInstant(java.time.ZoneId.systemDefault())
        .format(
            java.time.format.DateTimeFormatter.ofLocalizedDateTime(
                    java.time.format.FormatStyle.MEDIUM
                )
                .withLocale(AppLanguage.locale)
        )
}
    .getOrDefault(raw)
