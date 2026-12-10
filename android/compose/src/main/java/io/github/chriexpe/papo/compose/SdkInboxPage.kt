package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.generated.*
import java.time.Instant
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** One held authoritative row plus native acknowledgement feedback; no copied inbox authority. */
internal class SdkInboxRow(
    val record: FfiNotificationRecord,
    val value: FfiNotificationRecordView,
    val presentation: FfiInboxPresentation,
) {
    var acknowledged by mutableStateOf(false)
    val read: Boolean?
        get() = if (acknowledged) true else value.read

    val at: Instant? = sdkInboxTime(value.createdAt)
}

internal fun sdkInboxTime(value: String?): Instant? = value?.let {
    try {
        Instant.parse(it)
    } catch (_: java.time.DateTimeException) {
        null
    }
}

/**
 * Native page requests retain one exact service; teardown joins reads before releasing row handles.
 */
internal class SdkInboxPage(
    val owner: SdkSessionOwner,
    val server: FfiSavedServer,
    val account: FfiSavedAccount,
    private val service: FfiNotifications,
) {
    var rows by mutableStateOf<List<SdkInboxRow>>(emptyList())
        private set

    var cursor by mutableStateOf<FfiInboxCursor?>(null)
        private set

    var loading by mutableStateOf(false)
        private set

    var reading by mutableStateOf<Set<String>>(emptySet())
        private set

    var error by mutableStateOf("")
        private set

    private var failedMore = false
    private var closed = false
    val busy: Boolean
        get() = loading || reading.isNotEmpty()

    fun retry() = load(failedMore)

    fun load(more: Boolean = false) {
        if (closed || owner.isRetiring || busy || (more && cursor == null)) return
        val before = if (more) cursor else null
        loading = true
        error = ""
        failedMore = more
        owner.coroutineScope.launch {
            var received: FfiInboxPage? = null
            var accepted = false
            try {
                val page = service.inbox(before)
                received = page
                val next =
                    page.records.map { record ->
                        SdkInboxRow(record, record.snapshot(), service.inboxPresentation(record))
                    }
                if (!closed && !owner.isRetiring) {
                    val acknowledged = rows.filter { it.acknowledged }.map { it.value.id }.toSet()
                    next.forEach { it.acknowledged = it.value.id in acknowledged }
                    val previous = rows
                    rows = if (more) previous + next else next
                    cursor = page.next
                    accepted = true
                    if (!more) previous.forEach { it.record.close() }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                if (!closed) error = ui(R.string.inbox_load_failed)
            } finally {
                if (!accepted) received?.records?.forEach { it.close() }
                loading = false
            }
        }
    }

    /** One existing SDK batch; no splitting, replay or account lookup is performed here. */
    fun markRead(captured: List<SdkInboxRow>) {
        if (closed || owner.isRetiring || busy || captured.isEmpty()) return
        if (captured.size > 1_000 || captured.any { it !in rows }) return
        reading = captured.mapNotNull { it.value.id }.toSet()
        error = ""
        owner.coroutineScope.launch {
            try {
                withContext(NonCancellable) { service.markRead(captured.map { it.record }) }
                captured.forEach { it.acknowledged = true }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                if (!closed) {
                    error = ui(R.string.sdk_notification_inbox_unknown)
                    failedMore = false
                }
            } finally {
                reading = emptySet()
            }
        }
    }

    fun canOpen(row: SdkInboxRow): Boolean {
        if (closed || owner.isRetiring || row !in rows) return false
        return try {
            service.target(row.record).use { true }
        } catch (_: Exception) {
            false
        }
    }

    /** Receiver owns the returned exact wrapper; a held row never obtains a replacement session. */
    fun open(
        row: SdkInboxRow,
        conversation: SdkConversationTarget?,
        onOpen: (FfiSession, SdkConversationTarget, FfiTimelineOpen?) -> Unit,
    ) {
        if (closed || owner.isRetiring || row !in rows || conversation == null) return
        var transfer: FfiSession? = null
        try {
            service.target(row.record).use { target ->
                val location = target.location()
                if (conversation.id != location.channelId) return
                transfer = service.sessionForTarget(target)
                val original = checkNotNull(transfer)
                // Inbox creation time is not a canonical message cursor. The SDK resolves its
                // own held anchor or reports that this original cannot currently be opened.
                onOpen(original, conversation, FfiTimelineOpen.FocusedAt(location.messageId))
                transfer = null
            }
        } catch (_: Exception) {
            error = ui(R.string.sdk_notification_open_failed)
            failedMore = false
        } finally {
            transfer?.close()
        }
    }

    suspend fun close() {
        if (closed) return
        closed = true
        withContext(NonCancellable) {
            try {
                owner.close()
            } finally {
                rows.forEach { it.record.close() }
                rows = emptyList()
                cursor = null
                service.release()
                service.close()
            }
        }
    }
}
