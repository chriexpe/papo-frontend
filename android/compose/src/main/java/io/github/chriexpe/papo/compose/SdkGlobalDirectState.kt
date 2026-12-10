package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.DirectMessageState
import com.papo.sdk.ServerListState
import com.papo.sdk.directMessageDeliveries
import com.papo.sdk.generated.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** One actual account source for the global list, retained across native Activity recreation. */
internal class SdkDirectSource(val owner: SdkSessionOwner, val server: FfiSavedServer)

/** Native source lifetimes around Desktop's existing shown-account SDK direct-list projection. */
internal class SdkGlobalDirectState(val client: FfiClient) : ViewModel() {
    val registry = ServerListState()
    var sources by mutableStateOf<List<SdkDirectSource>>(emptyList())
        private set

    var direct by mutableStateOf(DirectMessageState())
        private set

    var unavailable by mutableStateOf<List<FfiSavedAccount>>(emptyList())
        private set

    var loaded by mutableStateOf(false)
    var available by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
    private var closed = false
    private val sourceChanges = Mutex()
    private var observed: Job? = null
    private var sourceIntent = 0L
    private var mounted: Any? = null

    private data class Pending(
        val owner: SdkSessionOwner,
        val channelId: String,
        val opening: FfiTimelineOpen?,
        val current: () -> Boolean,
        val onOpen: (FfiSession, SdkConversationTarget, FfiTimelineOpen?) -> Unit,
    )

    private var pending: Pending? = null

    fun mount(): Any = Any().also { mounted = it }

    fun isMounted(token: Any): Boolean = !closed && mounted === token

    fun synchronize() {
        if (closed || mounted == null) return
        val intent = ++sourceIntent
        viewModelScope.launch {
            sourceChanges.withLock {
                if (closed || intent != sourceIntent) return@withLock
                val desired =
                    registry.servers.items.mapNotNull { server ->
                        shownAccount(registry.accounts.items, server.id)?.let { server to it }
                    }
                val missing = mutableListOf<FfiSavedAccount>()
                val next = desired.mapNotNull { (server, account) ->
                    sources.firstOrNull {
                        it.owner.account == account.id &&
                            !it.owner.isRetiring &&
                            !it.owner.session.isClosed()
                    }
                        ?: try {
                            SdkDirectSource(
                                SdkSessionOwner(client.session(account.id), viewModelScope),
                                server,
                            )
                        } catch (_: Exception) {
                            missing += account
                            null
                        }
                }
                unavailable = missing
                if (next == sources && observed?.isActive == true) {
                    error = ""
                    return@withLock
                }
                val previous = sources
                var adopted = false
                try {
                    observed?.cancelAndJoin()
                    if (closed || intent != sourceIntent || mounted == null) return@withLock
                    sources = next
                    adopted = true
                    direct.close()
                    direct = DirectMessageState()
                    available = next.isEmpty()
                    previous.filter { it !in next }.forEach { it.owner.close() }
                    if (closed) return@withLock
                    if (next.isNotEmpty())
                        observed = viewModelScope.launch {
                            try {
                                directMessageDeliveries(next.map { it.owner.session }).collect {
                                    direct.apply(it)
                                    available = true
                                    error = ""
                                    resolvePending()
                                }
                            } catch (cancelled: CancellationException) {
                                throw cancelled
                            } catch (_: Exception) {
                                available = false
                                error = ui(R.string.sdk_global_direct_unavailable)
                            }
                        }
                    resolvePending()
                } finally {
                    if (!adopted) next.filter { it !in previous }.forEach { it.owner.close() }
                }
            }
        }
    }

    fun stopObserving(token: Any) {
        if (mounted !== token) return
        mounted = null
        observed?.cancel()
    }

    fun contains(owner: SdkSessionOwner): Boolean =
        !closed &&
            sources.any { it.owner === owner } &&
            !owner.isRetiring &&
            !owner.session.isClosed()

    fun route(
        owner: SdkSessionOwner,
        isCurrent: () -> Boolean,
        onOpen: (FfiSession, SdkConversationTarget, FfiTimelineOpen?) -> Unit,
    ): SdkConversationRoute =
        SdkConversationRoute(
            current = { contains(owner) && isCurrent() },
            resolved = { target, opening -> open(owner, target.id, opening, isCurrent, onOpen) },
            identified = { id, opening -> open(owner, id, opening, isCurrent, onOpen) },
        )

    private fun open(
        owner: SdkSessionOwner,
        channelId: String,
        opening: FfiTimelineOpen?,
        current: () -> Boolean,
        onOpen: (FfiSession, SdkConversationTarget, FfiTimelineOpen?) -> Unit,
    ) {
        if (!contains(owner) || !current()) return
        pending = Pending(owner, channelId, opening, current, onOpen)
        resolvePending()
    }

    private fun resolvePending() {
        val request = pending ?: return
        if (!contains(request.owner) || !request.current()) {
            pending = null
            return
        }
        val item =
            direct.rows.items.firstOrNull {
                it.account == request.owner.account && it.channelId == request.channelId
            } ?: return
        var retained: FfiSession? = null
        pending = null
        try {
            retained = request.owner.session.retain()
            request.onOpen(retained, SdkConversationTarget.Direct(item), request.opening)
            retained = null
        } catch (_: Exception) {
            error = ui(R.string.account_changed)
        } finally {
            retained?.close()
        }
    }

    override fun onCleared() {
        closed = true
        mounted = null
        sourceIntent++
        pending = null
        CoroutineScope(Dispatchers.Main.immediate).launch {
            withContext(NonCancellable) {
                observed?.cancelAndJoin()
                sources.forEach { it.owner.close() }
                sources = emptyList()
                direct.close()
                registry.close()
            }
        }
    }
}
