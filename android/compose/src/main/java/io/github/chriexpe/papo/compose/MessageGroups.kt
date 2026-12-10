package io.github.chriexpe.papo.compose

import java.time.Instant
import java.time.ZoneId

/** Messages closer than this share their author heading. */
private const val CONTINUATION_WINDOW_MS = 5 * 60 * 1000L

/**
 * Presentation only: a message continues the previous one (sharing its author heading) when the
 * same author wrote both within five minutes on the same local day. Each message stays separately
 * keyed for reading, media, replies and gestures.
 */
internal fun continues(
    previous: MessageItem,
    current: MessageItem,
    zone: ZoneId = ZoneId.systemDefault(),
): Boolean {
    fun identity(message: MessageItem): Pair<String, String> =
        message.external?.let { "external:${it.source}" to it.id.orEmpty() }
            ?: ("papo" to message.authorId)
    return identity(previous) == identity(current) &&
        current.atMillis >= previous.atMillis &&
        current.atMillis - previous.atMillis < CONTINUATION_WINDOW_MS &&
        Instant.ofEpochMilli(previous.atMillis).atZone(zone).toLocalDate() ==
            Instant.ofEpochMilli(current.atMillis).atZone(zone).toLocalDate()
}
