@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

@Composable
internal fun SdkMessageReactions(
    session: FfiSession,
    reactions: List<FfiReactionChip>,
    onReaction: (FfiReactionChip) -> Unit,
    onPeople: (FfiReactionChip) -> Unit,
) {
    val emojis = LocalSdkEmojiEntries.current
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        reactions.forEach { reaction ->
            val custom =
                (reaction.emoji as? FfiReactionEmoji.Custom)?.let { target ->
                    emojis.firstOrNull { it.id == target.emojiId }
                }
            val name =
                custom?.name
                    ?: (reaction.emoji as? FfiReactionEmoji.Unicode)?.glyph
                    ?: ui(R.string.server_sticker)
            Surface(
                shape = RoundedCornerShape(16.dp),
                color =
                    if (reaction.mine) MaterialTheme.colorScheme.primaryContainer
                    else MaterialTheme.colorScheme.surfaceContainerHigh,
                modifier =
                    Modifier.padding(vertical = 4.dp)
                        .combinedClickable(
                            onClick = {
                                if (reaction.canToggle && !reaction.waiting) onReaction(reaction)
                            },
                            onLongClick = { onPeople(reaction) },
                            onLongClickLabel = ui(R.string.see_who_reacted),
                            role = Role.Button,
                        )
                        .semantics {
                            contentDescription = ui(R.string.reaction_named, name)
                            stateDescription =
                                if (reaction.mine)
                                    ui(
                                        R.string.you_reacted_count,
                                        uiQuantity(
                                            R.plurals.reaction_count,
                                            reaction.count.toInt(),
                                        ),
                                    )
                                else uiQuantity(R.plurals.reaction_count, reaction.count.toInt())
                        },
            ) {
                Row(
                    Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (custom != null)
                        Box(Modifier.size(22.dp)) {
                            MediaImage(SdkMediaInput.Source(session, custom.source), name)
                        }
                    else Text(name)
                    Text(" ${reaction.count}")
                    if (reaction.waiting)
                        CircularProgressIndicator(
                            Modifier.padding(start = 4.dp).size(12.dp),
                            strokeWidth = 1.dp,
                        )
                }
            }
        }
    }
}
