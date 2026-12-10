package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiChannelItem
import com.papo.sdk.generated.FfiChannelKind

/**
 * The channel list as the Chats tab draws it: the SDK's backend order, with each category followed
 * by the channels whose `parentId` names it. A channel whose parent is not a listed category stays
 * where the backend put it; no position is re-sorted and no parent is invented.
 */
internal fun channelLayout(rows: List<FfiChannelItem>): List<FfiChannelItem> {
    val categories = rows.filter { it.kind == FfiChannelKind.CATEGORY }.mapTo(HashSet()) { it.id }
    val children = rows.filter { it.parentId in categories }.groupBy { it.parentId }
    val layout = ArrayList<FfiChannelItem>(rows.size)
    for (row in rows) {
        if (row.parentId in categories) continue
        layout += row
        if (row.kind == FfiChannelKind.CATEGORY) layout += children[row.id].orEmpty()
    }
    return layout
}
