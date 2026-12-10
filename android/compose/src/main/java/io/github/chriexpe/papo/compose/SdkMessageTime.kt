package io.github.chriexpe.papo.compose

import java.time.OffsetDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/** Wire timestamps identify an instant; the native device zone determines its displayed clock. */
internal fun sdkMessageTime(
    timestamp: String?,
    locale: Locale,
    zone: ZoneId = ZoneId.systemDefault(),
): String = runCatching {
    OffsetDateTime.parse(timestamp)
        .atZoneSameInstant(zone)
        .format(DateTimeFormatter.ofPattern("HH:mm", locale))
}
    .getOrDefault("")
