package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import com.papo.sdk.generated.FfiDateOrder
import com.papo.sdk.generated.FfiDateWords
import com.papo.sdk.generated.FfiSearch
import com.papo.sdk.generated.FfiSearchBatch
import com.papo.sdk.generated.FfiSearchCalendar
import com.papo.sdk.generated.FfiSearchCursor
import com.papo.sdk.generated.FfiSearchDraft
import com.papo.sdk.generated.FfiSearchDraftView
import com.papo.sdk.generated.FfiSearchHit
import com.papo.sdk.generated.FfiSearchResults
import com.papo.sdk.generated.FfiSearchScope
import com.papo.sdk.generated.FfiTimeZone
import java.time.LocalDate
import java.time.ZoneId
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.delay

/** How long the field's text rests before it is searched (desktop's rule). */
private const val SEARCH_AFTER_MS = 300L

/** One value the list under the field offers for the filter at the caret. */
internal data class SearchPick(val label: String, val detail: String?, val binding: String)

/**
 * Message search for one account, over the SDK's search surface: the field's text is read by the
 * SDK's grammar (filters, quotes, dates in the reader's calendar), searched once it rests, and
 * paged as the reader reaches the end. Results stay shown while the next search loads.
 */
@Stable
internal class MessageSearch(private val scope: AccountScope) : AutoCloseable {
    private val surface: FfiSearch? = runCatching { scope.session.openSearch() }.getOrNull()
    private var results: FfiSearchResults? = null

    /** The text the shown results answer; blank when none. */
    var query by mutableStateOf("")
        private set

    var batch by mutableStateOf<FfiSearchBatch?>(null)
        private set

    var loading by mutableStateOf(false)
        private set

    var failed by mutableStateOf(false)
        private set

    var draft by mutableStateOf<FfiSearchDraft?>(null)
        private set

    val view: FfiSearchDraftView?
        get() = draft?.let { runCatching { it.snapshot() }.getOrNull() }

    /** Whether the text is a search the SDK can run: no grammar problem. */
    val runnable: Boolean
        get() = view?.problem == null

    fun read(text: String) {
        draft =
            if (text.isBlank()) null
            else
                surface?.let {
                    runCatching { it.read(text, FfiSearchScope.Server, calendar()) }.getOrNull()
                }
    }

    /** The people, channels or dates that fit the filter at the caret. */
    fun picks(caret: Int): List<SearchPick> {
        val current = draft ?: return emptyList()
        val at = caret.toULong()
        val values = runCatching {
            current.suggestions(at)
        }
            .getOrDefault(emptyList())
            .map { SearchPick(it.name ?: it.binding, it.username, it.binding) }
        val dates = runCatching {
            current.dateSuggestions(at)
        }
            .getOrDefault(emptyList())
            .map { SearchPick(it.binding, null, it.binding) }
        return values + dates
    }

    /** Writes [pick] over the value of the filter at the caret, followed by one space. */
    fun apply(field: TextFieldValue, pick: SearchPick): TextFieldValue {
        val caret = field.selection.end
        val filter =
            view?.filters?.firstOrNull {
                caret.toULong() in it.keywordRange.start..it.valueRange.end
            } ?: return field
        val start = filter.valueRange.start.toInt().coerceIn(0, field.text.length)
        val end = filter.valueRange.end.toInt().coerceIn(start, field.text.length)
        val follows = field.text.getOrNull(end)?.isWhitespace() == true
        val value = if (follows) pick.binding else pick.binding + " "
        val text = field.text.replaceRange(start, end, value)
        return TextFieldValue(text, TextRange(start + value.length))
    }

    /** Runs [text]'s draft; a newer run cancels this one inside the SDK. */
    suspend fun run(text: String) {
        val current = draft ?: return
        val surface = surface ?: return
        loading = true
        failed = false
        try {
            val page = surface.search(current, FfiTimeZone.Iana(ZoneId.systemDefault().id))
            val fresh = page.results()
            results = fresh
            batch = fresh.snapshot()
            query = text
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            // A superseded search is not a failure; the newer one reports its own outcome.
            failed = true
        } finally {
            loading = false
        }
    }

    /** Loads the page after the shown results, if the SDK has one. */
    suspend fun more() {
        val cursor: FfiSearchCursor = batch?.next ?: return
        val surface = surface ?: return
        if (loading) return
        loading = true
        try {
            val page = surface.page(cursor)
            batch = results?.append(page) ?: batch
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            failed = true
        } finally {
            loading = false
        }
    }

    fun clear() {
        query = ""
        batch = null
        results = null
        failed = false
    }

    /** Where a hit opens: its conversation and message. */
    fun target(hit: FfiSearchHit) = surface?.let { runCatching { it.target(hit) }.getOrNull() }

    override fun close() {
        surface?.cancel()
        surface?.release()
    }
}

/** The reader's calendar for date filters: today here, and this language's way to write dates. */
private fun calendar(): FfiSearchCalendar {
    val portuguese = AppLanguage.locale.language == "pt"
    return FfiSearchCalendar(
        LocalDate.now().toString(),
        if (portuguese) FfiDateOrder.DAY_FIRST else FfiDateOrder.MONTH_FIRST,
        if (portuguese) FfiDateWords.PORTUGUESE else FfiDateWords.ENGLISH,
    )
}

/** One search surface for the account, read and run as [text] changes. */
@Composable
internal fun rememberMessageSearch(scope: AccountScope, text: String): MessageSearch {
    val search = remember(scope) { MessageSearch(scope) }
    DisposableEffect(search) { onDispose { search.close() } }
    LaunchedEffect(search, text) {
        search.read(text)
        if (text.isBlank() || !search.runnable) {
            search.clear()
            return@LaunchedEffect
        }
        delay(SEARCH_AFTER_MS)
        search.run(text)
    }
    return search
}
