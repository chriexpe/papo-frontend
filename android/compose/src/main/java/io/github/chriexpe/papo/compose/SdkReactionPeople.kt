@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch

/** Native filters and rows; shared Reactors owns self-first order, folding and page demand. */
@Composable
internal fun SdkReactionPeople(
    owner: SdkSessionOwner,
    message: FfiMessage,
    facts: FfiMessagePresentation?,
    initial: FfiReactionEmoji?,
    members: List<FfiMemberItem>,
    onProfile: (String) -> Unit,
    onToggle: (FfiReactionEmoji) -> Unit,
    onDismiss: () -> Unit,
) {
    val original = remember(message) { message.snapshot() }
    var selected by remember(original.id) { mutableStateOf(initial) }
    val catalog by rememberSdkEmojiCatalog(owner)
    val catalogView = remember(catalog) { catalog?.snapshot() }
    val chips = facts?.reactions.orEmpty()
    val confirmed = remember(chips) { chips.map { Triple(it.emoji, it.count, it.mine) } }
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
                items(chips, key = { it.emoji }) { chip ->
                    FilterChip(
                        selected == chip.emoji,
                        { selected = chip.emoji },
                        label = {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                SdkReactionGlyph(owner, chip.emoji, catalogView, 24)
                                Text(" ${chip.count}")
                            }
                        },
                    )
                }
            }
            chips
                .firstOrNull { it.emoji == selected }
                ?.let { chip ->
                    TextButton(
                        enabled = chip.canToggle && !owner.isRetiring,
                        onClick = { onToggle(chip.emoji) },
                    ) {
                        Text(
                            ui(
                                if (chip.mine) R.string.remove_my_reaction
                                else R.string.add_my_reaction
                            )
                        )
                    }
                }
            if (facts == null)
                CircularProgressIndicator(Modifier.padding(16.dp).size(24.dp), strokeWidth = 2.dp)
            else
                key(original.id, facts.generation, confirmed) {
                    SdkReactorRows(
                        owner,
                        message,
                        chips,
                        selected,
                        members,
                        onProfile = {
                            onDismiss()
                            onProfile(it)
                        },
                    )
                }
        }
    }
}

@Composable
private fun ColumnScope.SdkReactorRows(
    owner: SdkSessionOwner,
    message: FfiMessage,
    chips: List<FfiReactionChip>,
    filter: FfiReactionEmoji?,
    members: List<FfiMemberItem>,
    onProfile: (String) -> Unit,
) {
    val scope = rememberSdkSurfaceScope(owner)
    val view = remember(message) { message.snapshot() }
    var reducer by remember { mutableStateOf<FfiReactors?>(null) }
    var rows by remember { mutableStateOf<FfiReactorsView?>(null) }
    var cursor by remember { mutableStateOf<FfiReactorCursor?>(null) }
    var loading by remember { mutableStateOf(false) }
    var failed by remember { mutableStateOf(false) }
    var first by remember { mutableStateOf(true) }
    var request by remember { mutableStateOf<Job?>(null) }
    val selected by rememberUpdatedState(filter)
    fun load() {
        val original =
            reducer
                ?: try {
                    owner.session.openReactors(message, chips).also {
                        reducer = it
                        rows = it.snapshot(selected)
                    }
                } catch (_: Exception) {
                    failed = true
                    return
                }
        if (loading || owner.isRetiring || (!first && rows?.wantsMore != true)) return
        val channel = view.channelId ?: return
        val id = view.id ?: return
        loading = true
        failed = false
        request = scope.launch {
            try {
                val result =
                    owner.session.operations().use {
                        it.reactionUsers(channel, id, FfiHistoryOrder.ASCENDING, cursor)
                    }
                result.context.use { context ->
                    val page =
                        (result.value as? FfiOperationValue.Reactors)?.value
                            ?: throw FfiOperationException.InvalidData()
                    page.use {
                        currentCoroutineContext().ensureActive()
                        context.validate()
                        it.validate()
                        original.push(it)
                        val next = it.snapshot().next
                        val previous = cursor
                        cursor = next
                        previous?.close()
                        rows = original.snapshot(selected)
                        first = false
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                failed = true
            } finally {
                loading = false
            }
        }
    }
    DisposableEffect(owner, message) {
        try {
            reducer = owner.session.openReactors(message, chips)
            rows = reducer?.snapshot(filter)
            load()
        } catch (_: Exception) {
            failed = true
        }
        onDispose {
            request?.cancel()
            cursor?.close()
            cursor = null
            reducer?.use { it.release() }
            reducer = null
        }
    }
    LaunchedEffect(filter) {
        try {
            rows = reducer?.snapshot(filter)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            failed = true
        }
    }
    LazyColumn(Modifier.weight(1f, fill = false)) {
        items(rows?.rows.orEmpty(), key = { it.userId }) { person ->
            val member = members.firstOrNull { it.id == person.userId }
            val name = displayName(member?.nickname, member?.username) ?: ui(R.string.unknown)
            Row(
                Modifier.fillMaxWidth()
                    .clip(RoundedCornerShape(16.dp))
                    .clickable { onProfile(person.userId) }
                    .padding(vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                SdkUserAvatar(owner, person.userId, name)
                Text(
                    name,
                    color = member?.nameColour?.color() ?: MaterialTheme.colorScheme.onSurface,
                )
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
            CircularProgressIndicator(Modifier.padding(16.dp).size(24.dp), strokeWidth = 2.dp)
        failed -> TextButton(onClick = ::load) { Text(ui(R.string.retry_loading_reactions)) }
        rows?.wantsMore == true ->
            TextButton(onClick = ::load) { Text(ui(R.string.load_more_people)) }
        rows?.rows?.isEmpty() == true ->
            Text(
                ui(R.string.no_reactions_yet),
                Modifier.padding(vertical = 16.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
    }
}
