@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiHistoryOrder
import com.papo.sdk.generated.FfiMessagePresentation
import com.papo.sdk.generated.FfiOperationValue
import com.papo.sdk.generated.FfiReactionEmoji
import com.papo.sdk.generated.FfiReactorCursor
import com.papo.sdk.generated.FfiReactors
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.launch

/**
 * Who reacted to a message, one emoji at a time, in the established layout. The SDK folds the pages
 * it reads (oldest reaction first, you first) and says when more are wanted; this sheet only asks
 * for the next page and shows the rows.
 */
@Composable
internal fun ReactionPeople(
    scope: AccountScope,
    channelId: String,
    message: MessageItem,
    initial: FfiReactionEmoji?,
    onDismiss: () -> Unit,
) {
    val source = message.message ?: return
    val coroutines = rememberCoroutineScope()
    val openProfile = LocalOpenProfile.current
    val presentation by
        produceState<FfiMessagePresentation?>(null, source) {
            value = runCatching { scope.session.messagePresentation(source, null) }.getOrNull()
        }
    val chips = presentation?.reactions.orEmpty()
    var selected by remember(message.id) { mutableStateOf(initial) }
    val shown = selected ?: chips.firstOrNull()?.emoji
    val reactors =
        remember(presentation) {
            presentation?.let {
                runCatching { scope.session.openReactors(source, it.reactions) }.getOrNull()
            }
        }
    DisposableEffect(reactors) { onDispose { reactors?.release() } }
    var cursor by remember(reactors) { mutableStateOf<FfiReactorCursor?>(null) }
    var pages by remember(reactors) { mutableIntStateOf(0) }
    var loading by remember(reactors) { mutableStateOf(false) }
    var failed by remember(reactors) { mutableStateOf(false) }
    suspend fun load(into: FfiReactors) {
        loading = true
        failed = false
        try {
            val result =
                scope.session
                    .operations()
                    .reactionUsers(channelId, message.id, FfiHistoryOrder.ASCENDING, cursor)
            val page = (result.value as? FfiOperationValue.Reactors)?.value ?: error("no page")
            into.push(page)
            cursor = page.snapshot().next
            pages++
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            failed = true
        } finally {
            loading = false
        }
    }
    LaunchedEffect(reactors) { reactors?.let { load(it) } }
    val view = remember(reactors, pages, shown) { reactors?.snapshot(shown) }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.fillMaxWidth()
                .heightIn(max = 520.dp)
                .navigationBarsPadding()
                .padding(20.dp)
                .testTag("reaction-people")
        ) {
            Text(ui(R.string.reactions), style = MaterialTheme.typography.titleLarge)
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(chips, key = { it.emoji.key() }) { chip ->
                    FilterChip(
                        shown == chip.emoji,
                        { selected = chip.emoji },
                        label = {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                ReactionEmojiGlyph(chip.emoji, 24)
                                Text(" ${chip.count}")
                            }
                        },
                    )
                }
            }
            val chip = chips.firstOrNull { it.emoji == shown }
            if (chip != null && chip.canToggle)
                TextButton(
                    onClick = {
                        scope.work.launch {
                            scope.setReaction(channelId, message.id, chip.emoji, !chip.mine)
                        }
                    }
                ) {
                    Text(
                        if (chip.mine) ui(R.string.remove_my_reaction)
                        else ui(R.string.add_my_reaction)
                    )
                }
            LazyColumn(Modifier.weight(1f, fill = false)) {
                items(view?.rows.orEmpty(), key = { it.userId }) { person ->
                    val name = scope.memberName(person.userId) ?: ui(R.string.someone)
                    Row(
                        Modifier.fillMaxWidth()
                            .clip(RoundedCornerShape(16.dp))
                            .clickable {
                                onDismiss()
                                openProfile(person.userId)
                            }
                            .padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        UserAvatar(person.userId, name)
                        Text(name, color = userNameColor(person.userId))
                        if (person.you)
                            Text(
                                ui(R.string.you),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.labelSmall,
                            )
                    }
                }
            }
            when {
                loading ->
                    CircularProgressIndicator(
                        Modifier.padding(16.dp).size(24.dp),
                        strokeWidth = 2.dp,
                    )
                failed ->
                    TextButton(onClick = { reactors?.let { coroutines.launch { load(it) } } }) {
                        Text(ui(R.string.retry_loading_reactions))
                    }
                view != null && !view.exhausted && cursor != null ->
                    TextButton(onClick = { reactors?.let { coroutines.launch { load(it) } } }) {
                        Text(ui(R.string.load_more_people))
                    }
            }
        }
    }
}

internal fun FfiReactionEmoji.key(): String =
    when (this) {
        is FfiReactionEmoji.Custom -> "custom/$emojiId"
        is FfiReactionEmoji.Unicode -> "unicode/$glyph"
    }
