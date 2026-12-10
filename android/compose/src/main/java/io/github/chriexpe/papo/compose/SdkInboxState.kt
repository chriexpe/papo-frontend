package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.ServerListState
import com.papo.sdk.generated.*
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Native global page ownership only; account restoration and every inbox request remain SDK-owned.
 */
internal class SdkInboxState(val client: FfiClient) {
    val registry = ServerListState()
    val pages = mutableStateMapOf<FfiAccountId, SdkInboxPage>()
    val failures = mutableStateMapOf<FfiAccountId, String>()
    private val job = SupervisorJob()
    private val scope = CoroutineScope(job + Dispatchers.Main.immediate)
    private var closed = false
    var loaded by mutableStateOf(false)
    var error by mutableStateOf("")
    var message by mutableStateOf("")

    fun synchronize() {
        if (closed) return
        val accounts = registry.accounts.items
        val ids = accounts.map { it.id }.toSet()
        (pages.keys - ids).forEach { id ->
            pages.remove(id)?.let { old -> scope.launch { old.close() } }
        }
        (failures.keys - ids).forEach(failures::remove)
        accounts.forEach { account ->
            val previous = pages[account.id]
            if (previous != null && !previous.owner.session.isClosed()) return@forEach
            if (previous != null) {
                pages.remove(account.id)
                scope.launch { previous.close() }
            }
            open(account)
        }
    }

    fun retry(account: FfiSavedAccount) {
        if (!closed && account.id !in pages) open(account)
    }

    private fun open(account: FfiSavedAccount) {
        val server = registry.servers.items.firstOrNull { it.id == account.id.serverId } ?: return
        var original: FfiSession? = null
        var notifications: FfiNotifications? = null
        try {
            val session = client.session(account.id)
            original = session
            val service = session.notifications()
            notifications = service
            val page = SdkInboxPage(SdkSessionOwner(session, scope), server, account, service)
            original = null
            notifications = null
            pages[account.id] = page
            failures.remove(account.id)
            page.load()
        } catch (_: Exception) {
            failures[account.id] = ui(R.string.sdk_notification_account_unavailable)
        } finally {
            notifications?.release()
            notifications?.close()
            original?.close()
        }
    }

    fun markLoaded() {
        val batches =
            pages.values
                .map { page -> page to page.rows.filter { it.read == false } }
                .filter { it.second.isNotEmpty() }
        if (batches.isEmpty() || batches.any { it.first.busy }) return
        if (batches.size != 1 || batches.single().second.size > 1_000) {
            message = ui(R.string.sdk_notification_mark_loaded_gap)
            return
        }
        batches.single().let { (page, rows) -> page.markRead(rows) }
    }

    suspend fun close() {
        if (closed) return
        closed = true
        withContext(NonCancellable) {
            try {
                pages.values.toList().forEach { it.close() }
                pages.clear()
            } finally {
                job.cancelAndJoin()
                registry.close()
            }
        }
    }
}
