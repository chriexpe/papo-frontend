package io.github.chriexpe.papo.compose

import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch

internal enum class SdkMessagePanel {
    Menu,
    Reactions,
    Emoji,
    Delete,
    Embeds,
}

/** Original source plus native sheet selection, never a reconstructed message or action policy. */
@Stable
internal class SdkSelectedMessage(
    val original: FfiMessage,
    val observe: suspend () -> FfiSourceMessageSubscription,
    val onReply: ((FfiMessage) -> Unit)?,
    val onEdit: ((FfiMessage) -> Unit)?,
    val result: Boolean,
    val embedId: String?,
    panel: SdkMessagePanel = SdkMessagePanel.Menu,
    filter: FfiReactionEmoji? = null,
) {
    var panel by mutableStateOf(panel)
    var filter by mutableStateOf(filter)
}

@Stable
internal class SdkMessageInteractions(val reactions: SdkReactionActions) {
    var selected by mutableStateOf<SdkSelectedMessage?>(null)
        private set

    val covered: Boolean
        get() = selected != null || reactions.failure != null

    fun dismiss() {
        selected = null
    }

    fun menu(
        message: FfiMessage,
        observe: suspend () -> FfiSourceMessageSubscription,
        onReply: ((FfiMessage) -> Unit)? = null,
        onEdit: ((FfiMessage) -> Unit)? = null,
        result: Boolean = false,
        embedId: String? = null,
    ) {
        selected = SdkSelectedMessage(message, observe, onReply, onEdit, result, embedId)
    }

    fun people(
        message: FfiMessage,
        chip: FfiReactionChip,
        observe: suspend () -> FfiSourceMessageSubscription,
    ) {
        selected =
            SdkSelectedMessage(
                message,
                observe,
                null,
                null,
                false,
                null,
                SdkMessagePanel.Reactions,
                chip.emoji,
            )
    }
}

@Composable
internal fun rememberSdkMessageInteractions(owner: SdkSessionOwner): SdkMessageInteractions {
    val reactions: SdkReactionActions =
        viewModel(owner, "message-reactions") { SdkReactionActions(owner) }
    return remember(owner, reactions) { SdkMessageInteractions(reactions) }
}

/** A source observer remains attached while moving among the original message's native sheets. */
@Composable
internal fun SdkMessageInteractionOverlays(
    owner: SdkSessionOwner,
    interactions: SdkMessageInteractions,
    members: List<FfiMemberItem>,
    outgoingRevision: ULong,
    onProfile: (String) -> Unit,
) {
    val selected = interactions.selected
    selected?.let { source ->
        key(owner, source) {
            fun closeSelection() {
                if (interactions.selected === source) interactions.dismiss()
            }
            val scope = rememberSdkSurfaceScope(owner)
            var message by remember(source) { mutableStateOf(source.original) }
            var admitted by remember(source) { mutableStateOf(false) }
            var sourceFailed by remember(source) { mutableStateOf(false) }
            DisposableEffect(source) {
                val job =
                    scope.launch(start = CoroutineStart.UNDISPATCHED) {
                        var observation: FfiSourceMessageSubscription? = null
                        try {
                            observation = source.observe()
                            admitted = true
                            while (true) {
                                val next = observation.next() ?: break
                                // Immutable payload wrappers remain valid for the old displayed
                                // native
                                // frame and any already-admitted call, just as TimelineState leaves
                                // do.
                                message = next
                            }
                            closeSelection()
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (_: Exception) {
                            admitted = false
                            sourceFailed = true
                        } finally {
                            observation?.use { it.cancel() }
                        }
                    }
                onDispose { job.cancel() }
            }
            val view = remember(message) { message.snapshot() }
            val channel = view.channelId
            val id = view.id
            if (channel == null || id == null) {
                LaunchedEffect(source) { closeSelection() }
            } else {
                val capabilities by rememberConversationCapabilities(owner, channel)
                val pins = rememberSdkPins(owner, channel)
                val pinned = pins.contains(id)
                var facts by remember(message) { mutableStateOf<FfiMessagePresentation?>(null) }
                DisposableEffect(message, admitted, capabilities, outgoingRevision, pinned) {
                    val job = scope.launch {
                        facts = null
                        if (admitted)
                            try {
                                facts = owner.session.messagePresentation(message, pinned)
                            } catch (cancelled: CancellationException) {
                                throw cancelled
                            } catch (_: Exception) {
                                sourceFailed = true
                            }
                    }
                    onDispose { job.cancel() }
                }
                when (source.panel) {
                    SdkMessagePanel.Menu ->
                        SdkMessageActionSheet(
                            owner,
                            source,
                            message,
                            facts,
                            pinned,
                            members,
                            sourceFailed,
                            interactions.reactions,
                            ::closeSelection,
                        )
                    SdkMessagePanel.Emoji ->
                        SdkEmojiPicker(owner, ::closeSelection) { choice ->
                            if (admitted) interactions.reactions.toggle(message, choice.reaction())
                            closeSelection()
                        }
                    SdkMessagePanel.Reactions ->
                        SdkReactionPeople(
                            owner,
                            message,
                            facts,
                            source.filter,
                            members,
                            onProfile,
                            { emoji -> interactions.reactions.toggle(message, emoji) },
                            ::closeSelection,
                        )
                    SdkMessagePanel.Delete ->
                        SdkDeleteMessageDialog(
                            owner,
                            message,
                            pinned,
                            admitted && facts?.actions?.delete != null,
                            ::closeSelection,
                        )
                    SdkMessagePanel.Embeds ->
                        SdkEditMessageEmbeds(
                            owner,
                            message,
                            source.embedId,
                            admitted && facts?.actions?.edit == true,
                            ::closeSelection,
                        )
                }
            }
        }
    }
    interactions.reactions.failure?.let { error ->
        AlertDialog(
            onDismissRequest = interactions.reactions::dismissFailure,
            title = { Text(ui(R.string.reactions)) },
            text = { Text(ui(error)) },
            confirmButton = {
                TextButton(onClick = interactions.reactions::dismissFailure) {
                    Text(ui(R.string.close))
                }
            },
        )
    }
}

@Composable
private fun SdkDeleteMessageDialog(
    owner: SdkSessionOwner,
    message: FfiMessage,
    pinned: Boolean?,
    allowed: Boolean,
    onDismiss: () -> Unit,
) {
    val id = remember(message) { message.snapshot().id }
    val state: SdkDeleteMessageState =
        viewModel(owner, "delete-message/$id") { SdkDeleteMessageState(owner) }
    val completed = remember { state.completed }
    LaunchedEffect(state.completed) { if (state.completed > completed) onDismiss() }
    AlertDialog(
        onDismissRequest = { if (!state.busy) onDismiss() },
        title = { Text(ui(R.string.delete_this_message)) },
        text = {
            Text(
                ui(state.error ?: R.string.this_removes_the_message_for_everyone_you_can_t_undo_it),
                color =
                    if (state.error != null) MaterialTheme.colorScheme.error
                    else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        },
        confirmButton = {
            TextButton(
                enabled = (allowed || state.localId != null) && !state.busy && !state.uncertain,
                onClick = { state.confirm(message, pinned) },
            ) {
                Text(
                    ui(
                        if (state.localId != null) R.string.sdk_message_check_status
                        else R.string.delete
                    ),
                    color = MaterialTheme.colorScheme.error,
                )
            }
        },
        dismissButton = {
            TextButton(enabled = !state.busy, onClick = onDismiss) { Text(ui(R.string.cancel)) }
        },
    )
}
