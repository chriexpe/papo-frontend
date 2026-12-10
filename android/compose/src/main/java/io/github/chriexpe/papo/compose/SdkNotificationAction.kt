package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*
import java.time.Instant

/** A native posted item's original SDK source and opaque target, valid only for that item. */
internal class SdkNotificationAction(
    val source: FfiNotifications,
    val target: FfiNotificationTarget,
    val at: FfiChronologicalPoint?,
) : AutoCloseable {
    fun valid(): Boolean =
        try {
            source.currentTarget(target).use { true }
        } catch (_: Exception) {
            false
        }

    fun mutedBy(service: FfiNotifications, channels: Set<String>): Boolean =
        try {
            source.currentTarget(target).use { current ->
                service.validateTarget(current)
                current.location().channelId in channels
            }
        } catch (_: Exception) {
            false
        }

    /** Returns actual shared list metadata; missing rows never turn into fabricated channels. */
    fun resolve(): SdkNotificationOpening? {
        var transferred = false
        var original: FfiSession? = null
        try {
            source.currentTarget(target).use { current ->
                val location = current.location()
                val session = source.sessionForTarget(current)
                original = session
                val channels = session.observeChannels()
                val channel =
                    try {
                        channels.snapshot().items.firstOrNull { it.id == location.channelId }
                    } finally {
                        channels.cancel()
                        channels.close()
                    }
                val conversation =
                    if (channel != null && channel.kind != FfiChannelKind.CATEGORY)
                        SdkConversationTarget.Channel(channel)
                    else {
                        val directs = observeDirectMessages(listOf(session))
                        try {
                            directs
                                .snapshot()
                                .items
                                .firstOrNull { it.channelId == location.channelId }
                                ?.let { SdkConversationTarget.Direct(it) }
                        } finally {
                            directs.cancel()
                            directs.close()
                        }
                    } ?: return null
                source.validateTarget(current)
                val opening =
                    at?.let { FfiTimelineOpen.Focused(sdkNotificationCursor(it)) }
                        ?: FfiTimelineOpen.FocusedAt(location.messageId)
                transferred = true
                return SdkNotificationOpening(session, conversation, opening)
            }
        } finally {
            if (!transferred) original?.close()
        }
    }

    override fun close() {
        target.close()
        source.release()
        source.close()
    }
}

internal data class SdkNotificationOpening(
    val session: FfiSession,
    val conversation: SdkConversationTarget,
    val opening: FfiTimelineOpen,
)

/** Lossless native date representation of a real SDK message key, never an inbox timestamp. */
internal fun sdkNotificationCursor(point: FfiChronologicalPoint): FfiHistoryCursor =
    FfiHistoryCursor(
        Instant.ofEpochSecond(
                Math.floorDiv(point.createdAtUs, 1_000_000L),
                Math.floorMod(point.createdAtUs, 1_000_000L) * 1_000L,
            )
            .toString(),
        point.messageId,
    )

/** Native item ownership, not a claim ledger: stale taps/dismissals cannot consume replacements. */
internal class SdkNotificationItems<Item : AutoCloseable> {
    private data class Entry<Item>(val token: String, val item: Item)

    private val entries = mutableMapOf<String, Entry<Item>>()

    @Synchronized
    fun posted(tag: String, token: String, item: Item): Item? =
        entries.put(tag, Entry(token, item))?.item

    @Synchronized
    fun take(token: String): Item? {
        val tag = entries.entries.firstOrNull { it.value.token == token }?.key ?: return null
        return entries.remove(tag)?.item
    }

    @Synchronized
    fun prune(active: Map<String, String>): List<Item> {
        val removed = entries.filter { (tag, entry) -> active[tag] != entry.token }
        removed.keys.forEach(entries::remove)
        return removed.values.map { it.item }
    }

    fun removeWhere(predicate: (Item) -> Boolean): Map<String, Item> {
        val snapshot = synchronized(this) { entries.toMap() }
        val candidates = snapshot.filterValues { predicate(it.item) }
        return synchronized(this) {
            val removed = candidates.filter { (tag, entry) -> entries[tag] === entry }
            removed.keys.forEach(entries::remove)
            removed.mapValues { it.value.item }
        }
    }
}

/** Process-only native posted actions disappear on process death; cold taps open the SDK inbox. */
internal object SdkPostedNotifications {
    val items = SdkNotificationItems<SdkNotificationAction>()
}
