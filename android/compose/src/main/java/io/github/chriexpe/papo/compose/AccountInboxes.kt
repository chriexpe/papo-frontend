package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiAccountInbox
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.FfiInboxCursor
import com.papo.sdk.generated.FfiNotificationRecord
import com.papo.sdk.generated.FfiNotificationRecordView
import kotlin.coroutines.cancellation.CancellationException

/** One inbox row: the SDK's record (for read and open) and what it says. */
internal data class InboxEntry(
    val record: FfiNotificationRecord,
    val view: FfiNotificationRecordView,
) {
    val key: String = "${view.account.serverId}/${view.account.userId}/${view.id}"
}

/** One account's loaded inbox. */
internal data class AccountInbox(
    val entries: List<InboxEntry> = emptyList(),
    val next: FfiInboxCursor? = null,
    val loading: Boolean = false,
    /** The last page couldn't be read; Retry asks again. */
    val failed: Boolean = false,
)

/**
 * Every signed-in account's notification inbox as the SDK reads it from the server (the reliable
 * list, independent of banners): the first pages together (`notificationInboxes`), older pages per
 * account, and read acknowledgements, which only explicit Read sends. A failed account keeps its
 * Retry without erasing the others.
 */
@Stable
internal class AccountInboxes(private val client: FfiClient) {
    val accounts = mutableStateMapOf<FfiAccountId, AccountInbox>()

    /** Records acknowledged here, until the next reload brings their read state. */
    private val readHere = mutableStateMapOf<String, Boolean>()

    var marking by mutableStateOf(false)
        private set

    /** Whether [entry] is read, here or on the server. */
    fun read(entry: InboxEntry): Boolean = entry.view.read == true || readHere[entry.key] == true

    /** Every loaded entry, newest first. */
    val entries: List<InboxEntry>
        get() =
            accounts.values
                .flatMap { it.entries }
                .sortedWith(
                    compareByDescending<InboxEntry> { isoMillis(it.view.createdAt) }
                        .thenByDescending { it.view.id }
                )

    val unread: Int
        get() = entries.count { !read(it) }

    /** Reads every account's first page again. */
    suspend fun reload() {
        accounts.keys.toList().forEach { accounts[it] = accounts[it]!!.copy(loading = true) }
        val inboxes =
            try {
                client.notificationInboxes()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                accounts.keys.toList().forEach {
                    accounts[it] = accounts[it]!!.copy(loading = false, failed = true)
                }
                return
            }
        val seen = mutableSetOf<FfiAccountId>()
        inboxes.forEach { inbox ->
            when (inbox) {
                is FfiAccountInbox.Ready -> {
                    seen += inbox.account
                    accounts[inbox.account] =
                        AccountInbox(inbox.page.records.map(::entry), inbox.page.next)
                }
                is FfiAccountInbox.Retry -> {
                    seen += inbox.account
                    accounts[inbox.account] =
                        (accounts[inbox.account] ?: AccountInbox()).copy(
                            loading = false,
                            failed = true,
                        )
                }
                else -> {}
            }
        }
        accounts.keys.filterNot { it in seen }.forEach { accounts.remove(it) }
        readHere.clear()
    }

    /** Reads [account]'s next older page. */
    suspend fun more(account: FfiAccountId) {
        val current = accounts[account] ?: return
        val cursor = current.next ?: return
        if (current.loading) return
        accounts[account] = current.copy(loading = true, failed = false)
        val notifications =
            try {
                client.session(account).notifications()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                accounts[account] = current.copy(loading = false, failed = true)
                return
            }
        try {
            val page = notifications.inbox(cursor)
            val known = accounts[account] ?: return
            accounts[account] =
                known.copy(
                    entries = known.entries + page.records.map(::entry),
                    next = page.next,
                    loading = false,
                )
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            accounts[account] = current.copy(loading = false, failed = true)
        } finally {
            notifications.release()
        }
    }

    /** Acknowledges [entries] on their accounts; true when every account took them. */
    suspend fun markRead(entries: List<InboxEntry>): Boolean {
        var all = true
        entries
            .filterNot(::read)
            .groupBy { it.view.account }
            .forEach { (account, unread) ->
                val done =
                    try {
                        val notifications = client.session(account).notifications()
                        try {
                            notifications.markRead(unread.map { it.record })
                        } finally {
                            notifications.release()
                        }
                        true
                    } catch (cancellation: CancellationException) {
                        throw cancellation
                    } catch (_: Exception) {
                        false
                    }
                if (done) unread.forEach { readHere[it.key] = true } else all = false
            }
        return all
    }

    /** Marks every loaded unread entry read, all accounts at once. */
    suspend fun markLoaded(): Boolean {
        marking = true
        return try {
            markRead(entries)
        } finally {
            marking = false
        }
    }

    private fun entry(record: FfiNotificationRecord) = InboxEntry(record, record.snapshot())
}
