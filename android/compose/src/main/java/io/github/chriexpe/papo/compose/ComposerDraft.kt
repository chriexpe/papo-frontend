package io.github.chriexpe.papo.compose

import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import org.json.JSONArray
import org.json.JSONObject

internal data class ComposerMention(
    val start: Int,
    val label: String,
    val userId: String,
    val allowAdjacent: Boolean = false,
) {
    val end
        get() = start + label.length + 1

    fun valid(text: String) =
        start >= 0 &&
            end <= text.length &&
            text.substring(start, end) == "@$label" &&
            (allowAdjacent ||
                (start == 0 || mentionBoundary(text[start - 1])) &&
                    (end == text.length || mentionBoundary(text[end])))
}

internal fun mentionBoundary(c: Char) = !c.isLetterOrDigit() && c != '_' && c != '<'

internal data class ComposerDraft(
    val value: TextFieldValue = TextFieldValue(""),
    val mentions: List<ComposerMention> = emptyList(),
) {
    val text
        get() = value.text

    fun json() =
        JSONArray()
            .apply {
                mentions.forEach {
                    put(
                        JSONObject()
                            .put("start", it.start)
                            .put("label", it.label)
                            .put("id", it.userId)
                            .put("adjacent", it.allowAdjacent)
                    )
                }
            }
            .toString()

    fun edited(next: TextFieldValue): ComposerDraft {
        if (next.text == text) return copy(value = next)
        var prefix = 0
        while (
            prefix < text.length && prefix < next.text.length && text[prefix] == next.text[prefix]
        ) prefix++
        var suffix = 0
        while (
            suffix < text.length - prefix &&
                suffix < next.text.length - prefix &&
                text[text.lastIndex - suffix] == next.text[next.text.lastIndex - suffix]
        ) suffix++
        var oldEnd = text.length - suffix
        // Text comparison alone cannot distinguish deleting the first of two
        // equal labels. Prefer the actual selection/caret edit when it matches.
        val selected = value.selection
        val delta = next.text.length - text.length
        val candidates = mutableListOf(selected.min to selected.max)
        if (selected.collapsed && delta < 0) {
            candidates.add((selected.start + delta).coerceAtLeast(0) to selected.start)
            candidates.add(selected.start to (selected.start - delta).coerceAtMost(text.length))
        }
        candidates
            .firstOrNull { (start, end) ->
                val inserted = next.text.length - (text.length - (end - start))
                inserted >= 0 &&
                    start + inserted <= next.text.length &&
                    text.replaceRange(start, end, next.text.substring(start, start + inserted)) ==
                        next.text
            }
            ?.let { (start, end) ->
                prefix = start
                oldEnd = end
            }
        val retained = mentions.mapNotNull { m ->
            val moved =
                when {
                    m.end <= prefix -> m
                    m.start >= oldEnd -> m.copy(start = m.start + delta)
                    else -> null
                }
            moved?.takeIf { it.valid(next.text) }
        }
        return ComposerDraft(next, retained)
    }

    fun deleteSticker(next: TextFieldValue, stickers: List<IntRange>): ComposerDraft {
        if (value.selection.collapsed && next.text.length == text.length - 1) {
            val cursor = value.selection.start
            val range = stickers.firstOrNull { r ->
                (cursor == r.last + 1 && next.text == text.removeRange(cursor - 1, cursor)) ||
                    (cursor == r.first && next.text == text.removeRange(cursor, cursor + 1))
            }
            if (range != null)
                return edited(
                    TextFieldValue(
                        text.removeRange(range.first, range.last + 1),
                        TextRange(range.first),
                    )
                )
        }
        return edited(next)
    }

    companion object {
        fun restore(text: String, json: String, selection: Int = text.length): ComposerDraft {
            val bindings = runCatching {
                val a = JSONArray(json)
                (0 until a.length()).map {
                    val m = a.getJSONObject(it)
                    ComposerMention(
                        m.getInt("start"),
                        m.getString("label"),
                        m.getString("id"),
                        m.optBoolean("adjacent"),
                    )
                }
            }
                .getOrDefault(emptyList())
            return ComposerDraft(
                TextFieldValue(text, TextRange(selection.coerceIn(0, text.length))),
                bindings.filter { it.valid(text) },
            )
        }

        val Saver: Saver<ComposerDraft, Any> =
            listSaver(
                save = {
                    listOf(it.text, it.json(), it.value.selection.start, it.value.selection.end)
                },
                restore = {
                    restore(it[0] as String, it[1] as String)
                        .copy(
                            value =
                                TextFieldValue(
                                    it[0] as String,
                                    TextRange(it[2] as Int, it[3] as Int),
                                )
                        )
                },
            )
    }
}
