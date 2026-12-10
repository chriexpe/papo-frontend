@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

/** Original reaction pills; the SDK supplies confirmed counts and unresolved-toggle state. */
@Composable
internal fun SdkMessageReactions(
    owner: SdkSessionOwner,
    presentation: FfiMessagePresentation,
    onReaction: (FfiReactionChip) -> Unit,
    onPeople: (FfiReactionChip) -> Unit,
) {
    if (presentation.reactions.isEmpty()) return
    val catalog by rememberSdkEmojiCatalog(owner)
    val emojis = remember(catalog) { catalog?.snapshot() }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        presentation.reactions.forEach { reaction ->
            val name =
                when (val emoji = reaction.emoji) {
                    is FfiReactionEmoji.Custom ->
                        emojis?.emojis?.firstOrNull { it.id == emoji.emojiId }?.name
                            ?: ui(R.string.server_sticker)
                    is FfiReactionEmoji.Unicode -> emoji.glyph
                }
            Surface(
                shape = RoundedCornerShape(16.dp),
                color =
                    if (reaction.mine) MaterialTheme.colorScheme.primaryContainer
                    else if (MaterialTheme.colorScheme.surface.luminance() < .5f) Color(0xFF2E2E32)
                    else Color(0xFFECECEF),
                modifier =
                    Modifier.padding(vertical = 4.dp)
                        .clip(RoundedCornerShape(16.dp))
                        .combinedClickable(
                            onClick = {
                                if (reaction.canToggle && !reaction.waiting) onReaction(reaction)
                            },
                            onLongClick =
                                if (presentation.actions.viewReactions) ({ onPeople(reaction) })
                                else null,
                            onLongClickLabel = ui(R.string.see_who_reacted),
                            role = Role.Button,
                        )
                        .semantics {
                            contentDescription = ui(R.string.reaction_named, name)
                            val count =
                                uiQuantity(
                                    R.plurals.reaction_count,
                                    reaction.count.coerceAtMost(Int.MAX_VALUE.toULong()).toInt(),
                                )
                            val confirmed =
                                if (reaction.mine) ui(R.string.you_reacted_count, count) else count
                            stateDescription =
                                if (reaction.waiting) "$confirmed · ${ui(R.string.sending)}"
                                else confirmed
                        },
            ) {
                Row(
                    Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    SdkReactionGlyph(owner, reaction.emoji, emojis, 22)
                    Text(" ${reaction.count}")
                }
            }
        }
    }
}
