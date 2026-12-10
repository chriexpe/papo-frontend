package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.text.input.TextFieldValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore

/** Cache the exact native lazy-list key once when a shared row arrives; retain its original hit. */
internal class SdkSearchRow(val hit: FfiSearchHit) {
    val id: String =
        hit.snapshot().let { view ->
            try {
                view.key.messageId
            } finally {
                view.message.close()
                view.content.close()
            }
        }
}

/** Native search field and incremental applied rows. The SDK retains all query/cursor authority. */
internal class SdkSearchState(val owner: SdkSessionOwner) : ViewModel(owner.childScope()) {
    val service = owner.session.openSearch()
    val hydrationSlots = Semaphore(2)
    var query by mutableStateOf(TextFieldValue())
    var draft by mutableStateOf<FfiSearchDraft?>(null)
        private set

    var analysis by mutableStateOf<FfiSearchDraftView?>(null)
        private set

    val hits = mutableStateListOf<SdkSearchRow>()
    var count by mutableStateOf<FfiSearchCount?>(null)
        private set

    var loading by mutableStateOf(false)
        private set

    var failure by mutableStateOf(false)
        private set

    var hasMore by mutableStateOf(false)
        private set

    var revision by mutableIntStateOf(0)
        private set

    var displayedFor by mutableStateOf<String?>(null)
        private set

    private var results: FfiSearchResults? = null
    private var next: FfiSearchCursor? = null
    private var request: Job? = null
    private var requestToken: Any = Any()
    private var requested: Triple<String, FfiSearchDraftView?, ULong?>? = null
    private var zone: FfiTimeZone = FfiTimeZone.Fixed(0)
    private var catalog: FfiEmojiCatalog? = null

    fun analyze(
        calendar: FfiSearchCalendar,
        timezone: FfiTimeZone,
        generation: ULong?,
        online: Boolean,
    ) {
        if (owner.isRetiring) return
        zone = timezone
        val fresh =
            try {
                service.read(query.text, FfiSearchScope.Server, calendar)
            } catch (_: Exception) {
                replaceDraft(null)
                analysis = null
                cancelResults()
                failure = true
                return
            }
        val view = fresh.snapshot()
        replaceDraft(fresh)
        analysis = view
        val key = Triple(query.text, view, generation)
        if (requested == key && online) return
        requested = key
        cancelResults()
        if (query.text.isBlank() || view.problem != null || !online) return
        first(fresh, key, debounce = true)
    }

    fun retry() {
        val current = draft ?: return
        val key = requested ?: return
        if (loading || owner.isRetiring || analysis?.problem != null) return
        cancelResults()
        first(current, key, debounce = false)
    }

    private fun first(
        original: FfiSearchDraft,
        key: Triple<String, FfiSearchDraftView?, ULong?>,
        debounce: Boolean,
    ) {
        val token = Any().also { requestToken = it }
        loading = true
        failure = false
        request = viewModelScope.launch {
            var unadopted: FfiSearchResults? = null
            try {
                if (debounce) delay(300)
                service.search(original, zone).use { page -> unadopted = page.results() }
                currentCoroutineContext().ensureActive()
                if (requested != key || requestToken !== token) return@launch
                val accumulator = checkNotNull(unadopted)
                val batch = catalog?.let(accumulator::setCustomEmojis) ?: accumulator.snapshot()
                results = accumulator
                unadopted = null
                apply(batch, replace = true)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: FfiSearchException.Cancelled) {
                /* A replaced query has no visible failure. */
            } catch (_: Exception) {
                if (requestToken === token) failure = true
            } finally {
                unadopted?.close()
                if (requestToken === token) loading = false
            }
        }
    }

    fun more() {
        val cursor = next ?: return
        val accumulator = results ?: return
        val key = requested ?: return
        if (loading || owner.isRetiring) return
        val token = Any().also { requestToken = it }
        loading = true
        failure = false
        request = viewModelScope.launch {
            try {
                service.page(cursor).use { page ->
                    currentCoroutineContext().ensureActive()
                    if (requested == key && requestToken === token && results === accumulator)
                        apply(accumulator.append(page), replace = false)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: FfiSearchException.Cancelled) {} catch (_: Exception) {
                if (requestToken === token) failure = true
            } finally {
                if (requestToken === token) loading = false
            }
        }
    }

    fun emojis(value: FfiEmojiCatalog?) {
        if (catalog === value) return
        catalog = value
        if (value != null)
            try {
                results?.setCustomEmojis(value)?.let { apply(it, replace = true) }
            } catch (_: Exception) {
                failure = true
            }
    }

    private fun apply(batch: FfiSearchBatch, replace: Boolean) {
        val previous = next
        val rows = batch.items.map(::SdkSearchRow)
        Snapshot.withMutableSnapshot {
            if (replace) hits.clear()
            hits.addAll(rows)
            count = batch.count
            displayedFor = requested?.first
            next = batch.next
            hasMore = batch.next != null
            revision++
        }
        previous?.close()
    }

    private fun cancelResults() {
        requestToken = Any()
        request?.cancel()
        service.cancel()
        results?.close()
        results = null
        next?.close()
        next = null
        Snapshot.withMutableSnapshot {
            hits.clear()
            count = null
            displayedFor = null
            hasMore = false
            loading = false
            failure = false
            revision++
        }
    }

    fun stop() {
        requested = null
        cancelResults()
        replaceDraft(null)
        catalog = null
    }

    private fun replaceDraft(next: FfiSearchDraft?) {
        val previous = draft
        draft = next
        if (previous === next || previous == null) return
        // A debounced/current request may still hold the original native wrapper. End that
        // borrow with its actual job, rather than closing it underneath a later FFI lowering.
        val reader = request
        if (reader == null || reader.isCompleted) previous.close()
        else reader.invokeOnCompletion { previous.close() }
    }

    override fun onCleared() {
        service.release()
        service.close()
        results?.close()
        next?.close()
        replaceDraft(null)
        catalog = null
    }
}
