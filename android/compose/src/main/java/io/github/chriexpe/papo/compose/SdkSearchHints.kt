package io.github.chriexpe.papo.compose

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import com.papo.sdk.generated.*

/** One native replacement at an exact SDK UTF-16 range, not a second search grammar. */
internal data class SdkSearchHint(
    val range: FfiTextRange,
    val binding: String,
    val label: String,
    val complete: Boolean = true,
)

internal fun applySdkSearchHint(value: TextFieldValue, hint: SdkSearchHint): TextFieldValue {
    if (hint.range.end > value.text.length.toULong() || hint.range.start > hint.range.end)
        return value
    val start = hint.range.start.toInt()
    val end = hint.range.end.toInt()
    val prefix = value.text.take(start) + hint.binding
    val suffix = value.text.drop(end)
    val text =
        prefix +
            (if (hint.complete) " " else "") +
            (if (hint.complete) suffix.trimStart() else suffix)
    return TextFieldValue(text, TextRange(prefix.length + if (hint.complete) 1 else 0))
}

/**
 * Native field-list placement follows Desktop search_field; resolution and bindings stay shared.
 */
internal fun sdkSearchHints(draft: FfiSearchDraft, raw: String, caret: Int): List<SdkSearchHint> {
    if (raw.isBlank())
        return draft.offeredFilters().map { keyword ->
            val binding =
                ui(
                    when (keyword) {
                        FfiSearchKeyword.FROM -> R.string.sdk_search_from
                        FfiSearchKeyword.IN -> R.string.sdk_search_in
                        FfiSearchKeyword.HAS -> R.string.sdk_search_has
                        FfiSearchKeyword.MENTIONS -> R.string.sdk_search_mentions
                        FfiSearchKeyword.BEFORE -> R.string.sdk_search_before
                        FfiSearchKeyword.AFTER -> R.string.sdk_search_after
                        FfiSearchKeyword.DURING -> R.string.sdk_search_during
                    }
                )
            val label =
                when (keyword) {
                    FfiSearchKeyword.FROM -> ui(R.string.search_filter_author, binding)
                    FfiSearchKeyword.IN -> ui(R.string.search_filter_channel, binding)
                    FfiSearchKeyword.HAS -> ui(R.string.search_filter_content, binding)
                    FfiSearchKeyword.MENTIONS -> ui(R.string.search_filter_mention, binding)
                    else -> ui(R.string.sdk_search_filter_date, binding)
                }
            SdkSearchHint(FfiTextRange(0u, raw.length.toULong()), binding, label, false)
        }
    val view = draft.snapshot()
    val position = caret.coerceIn(0, raw.length).toULong()
    val filter =
        view.filters.firstOrNull {
            position >= it.valueRange.start && position <= it.valueRange.end
        }
            ?: view.filters.firstOrNull { it.resolved is FfiSearchValue.Ambiguous }
            ?: return emptyList()
    if (filter.resolved == FfiSearchValue.Unavailable) return emptyList()
    val at =
        if (position in filter.valueRange.start..filter.valueRange.end) position
        else filter.valueRange.end
    val dates = draft.dateSuggestions(at)
    if (dates.isNotEmpty())
        return dates.map { SdkSearchHint(filter.valueRange, it.binding, it.binding) }
    val candidates = draft.suggestions(at)
    if (candidates.size == 1 && candidates.single().binding == filter.value) return emptyList()
    return candidates.map { item ->
        val name = item.name ?: item.binding
        val label = item.username?.takeUnless { it == name }?.let { "$name · @$it" } ?: name
        SdkSearchHint(filter.valueRange, item.binding, label)
    }
}
