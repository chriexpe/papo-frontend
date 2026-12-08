package com.papo.sdk

import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.snapshots.Snapshot

/**
 * Mechanical list edits shared by concrete generated diff adapters; no sorting or policy lives
 * here.
 */
sealed interface SdkListEdit<out Item> {
    data class Append<Item>(val values: List<Item>) : SdkListEdit<Item>

    data object Clear : SdkListEdit<Nothing>

    data class PushFront<Item>(val value: Item) : SdkListEdit<Item>

    data class PushBack<Item>(val value: Item) : SdkListEdit<Item>

    data object PopFront : SdkListEdit<Nothing>

    data object PopBack : SdkListEdit<Nothing>

    data class Insert<Item>(val index: ULong, val value: Item) : SdkListEdit<Item>

    data class Set<Item>(val index: ULong, val value: Item) : SdkListEdit<Item>

    data class Remove(val index: ULong) : SdkListEdit<Nothing>

    data class Truncate(val length: ULong) : SdkListEdit<Nothing>

    data class Reset<Item>(val values: List<Item>) : SdkListEdit<Item>
}

/**
 * A malformed or unrepresentable boundary edit. Contents and identities are deliberately omitted.
 */
sealed class SdkListException : Exception() {
    class IndexOverflow : SdkListException()

    class IndexOutOfBounds : SdkListException()
}

/**
 * Native observable list storage. Shared services decide identities, order, grouping and Reset.
 *
 * Call from one native UI owner on the main dispatcher. Unchanged items keep the same Kotlin
 * instances; a batch publishes once. The native scroll anchor remains a message/item identity.
 */
class SdkList<Item> {
    private val storage = mutableStateListOf<Item>()
    val items: List<Item>
        get() = storage

    fun reset(values: List<Item>) {
        Snapshot.withMutableSnapshot { resetInSnapshot(values) }
    }

    fun <Diff> apply(diffs: List<Diff>, decode: (Diff) -> SdkListEdit<Item>) {
        Snapshot.withMutableSnapshot { applyInSnapshot(diffs, decode) }
    }

    internal fun resetInSnapshot(values: List<Item>) {
        storage.clear()
        storage.addAll(values)
    }

    internal fun <Diff> applyInSnapshot(diffs: List<Diff>, decode: (Diff) -> SdkListEdit<Item>) {
        for (diff in diffs) applyEdit(decode(diff))
    }

    private fun applyEdit(edit: SdkListEdit<Item>) {
        when (edit) {
            is SdkListEdit.Append -> {
                checkGrowth(edit.values.size)
                storage.addAll(edit.values)
            }
            SdkListEdit.Clear -> storage.clear()
            is SdkListEdit.PushFront -> {
                checkGrowth(1)
                storage.add(0, edit.value)
            }
            is SdkListEdit.PushBack -> {
                checkGrowth(1)
                storage.add(edit.value)
            }
            SdkListEdit.PopFront -> storage.removeAt(0uL.listIndex(items.size, insertion = false))
            SdkListEdit.PopBack -> {
                if (items.isEmpty()) throw SdkListException.IndexOutOfBounds()
                storage.removeAt(items.lastIndex)
            }
            is SdkListEdit.Insert -> {
                val index = edit.index.listIndex(items.size, insertion = true)
                checkGrowth(1)
                storage.add(index, edit.value)
            }
            is SdkListEdit.Set ->
                storage[edit.index.listIndex(items.size, insertion = false)] = edit.value
            is SdkListEdit.Remove ->
                storage.removeAt(edit.index.listIndex(items.size, insertion = false))
            is SdkListEdit.Truncate -> {
                val length = edit.length.listIndex(items.size, insertion = true)
                storage.removeRange(length, items.size)
            }
            is SdkListEdit.Reset -> resetInSnapshot(edit.values)
        }
    }

    private fun checkGrowth(count: Int) {
        if (count > Int.MAX_VALUE - items.size) throw SdkListException.IndexOverflow()
    }
}

/** Unsigned foreign positions must never wrap into negative JVM list indices. */
internal fun ULong.listIndex(size: Int, insertion: Boolean): Int {
    if (this > Int.MAX_VALUE.toULong()) throw SdkListException.IndexOverflow()
    val index = toInt()
    if (index > size || (!insertion && index == size)) throw SdkListException.IndexOutOfBounds()
    return index
}
