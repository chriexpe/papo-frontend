package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiTimelineItem

/**
 * The composer and what floats on it: the opening/catch-up progress pill, completions, typing, the
 * reply strip, the input with its actions, and a send problem.
 */
@Composable
internal fun BoxScope.ConversationComposerBar(
    scope: AccountScope,
    channelId: String,
    channelName: String,
    direct: Boolean,
    composer: ConversationComposer,
    rows: List<FfiTimelineItem>,
    opening: Boolean,
    seeking: Boolean,
    focusRequester: androidx.compose.ui.focus.FocusRequester,
    onCancelOpening: () -> Unit,
    onOpenOriginal: (String) -> Unit,
    onSent: () -> Unit,
    onEmoji: () -> Unit,
    onGif: () -> Unit,
    onHeight: (Dp) -> Unit,
) {
    val dimensions = LocalUiDimensions.current
    val density = LocalDensity.current
    val appearance = LocalClientPreferences.current
    val composerDraft = composer.draft
    var focused by remember(channelId) { mutableStateOf(false) }
    var options by remember(channelId) { mutableStateOf<String?>(null) }
    var embedEditor by remember(channelId) { mutableStateOf(false) }
    // As before: cards that break the backend's rules open the editor instead of sending.
    fun requestSend() {
        if (embedIssues(composer.embeds, composer.tiles.embedFiles()).isNotEmpty())
            embedEditor = true
        else composer.send(onSent)
    }
    // The timeline is covered while either dialog is open, and only then.
    val covering = embedEditor || options != null
    LaunchedEffect(covering) { composer.covering = covering }
    DisposableEffect(composer) { onDispose { composer.covering = false } }
    if (embedEditor)
        EmbedDraftEditor(
            composer.embeds,
            composer.tiles.embedFiles(),
            onApply = {
                composer.replaceEmbeds(it)
                embedEditor = false
            },
            onDismiss = { embedEditor = false },
        )
    options?.let { key ->
        val tile = composer.tiles.firstOrNull { it.key == key }
        if (tile == null) options = null
        else
            AttachmentOptions(
                tile,
                onApply = { changed -> composer.change(key) { changed } },
                onDismiss = { options = null },
            )
    }
    Column(
        Modifier.align(Alignment.BottomCenter)
            .fillMaxWidth()
            .onSizeChanged { onHeight(with(density) { it.height.toDp() }) }
            .testTag("chat-composer")
            .padding(dimensions.composerPadding)
    ) {
        if (opening || seeking)
            GlassPill(Modifier.fillMaxWidth().padding(bottom = 8.dp), radius = 24) {
                Row(
                    Modifier.padding(start = 16.dp, end = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                    Text(
                        if (seeking) ui(R.string.loading_earlier_unread_messages)
                        else ui(R.string.opening_original_message),
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.weight(1f),
                    )
                    TextButton(onClick = onCancelOpening) { Text(ui(R.string.cancel)) }
                }
            }
        if (focused) ComposerSuggestions(composerDraft, scope, channelId) { composer.update(it) }
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(dimensions.composerGap),
            verticalAlignment = Alignment.Bottom,
        ) {
            val recording = composer.recorder.shown
            val focusManager = androidx.compose.ui.platform.LocalFocusManager.current
            val keyboard = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
            // As before: the keyboard goes away while the recorder takes the field's place.
            androidx.compose.runtime.LaunchedEffect(recording != null) {
                if (recording != null) {
                    focusManager.clearFocus()
                    keyboard?.hide()
                }
            }
            AttachmentActions(composer, enabled = composer.unsettled == 0 && recording == null)
            Column(Modifier.weight(1f)) {
                TypingIndicator(scope.typingNames(channelId), "")
                GlassPill(radius = 28) {
                    if (recording != null) RecorderBar(composer.recorder, recording, onSent)
                    else
                        Column {
                            val reply = composer.reply
                            if (reply != null)
                                Row(
                                    Modifier.testTag("composer-reply")
                                        .clickable(
                                            role = Role.Button,
                                            onClickLabel = ui(R.string.open_original_message),
                                        ) {
                                            onOpenOriginal(reply)
                                        }
                                        .padding(start = 18.dp, top = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Icon(
                                        Icons.Outlined.Reply,
                                        null,
                                        Modifier.size(18.dp),
                                        tint = MaterialTheme.colorScheme.primary,
                                    )
                                    val original =
                                        remember(rows.size, reply) {
                                            rows.firstNotNullOfOrNull { row ->
                                                (row as? FfiTimelineItem.Message)
                                                    ?.takeIf { it.id == reply }
                                                    ?.let { scope.replyLine(it) }
                                            }
                                        }
                                    Text(
                                        original ?: ui(R.string.reply_to_message),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        style = MaterialTheme.typography.labelMedium,
                                        modifier = Modifier.weight(1f).padding(start = 8.dp),
                                    )
                                    IconButton(onClick = { composer.replyTo(null) }) {
                                        Icon(
                                            Icons.Outlined.Close,
                                            ui(R.string.cancel_reply),
                                            Modifier.size(18.dp),
                                        )
                                    }
                                }
                            PendingAttachments(
                                composer.tiles,
                                enabled = composer.unsettled == 0,
                                edit = { options = it.key },
                                remove = { composer.remove(it.key) },
                            )
                            if (composer.embeds.isNotEmpty()) {
                                val valid =
                                    embedIssues(composer.embeds, composer.tiles.embedFiles())
                                        .isEmpty()
                                AssistChip(
                                    onClick = { embedEditor = true },
                                    label = {
                                        Text(
                                            uiQuantity(
                                                if (valid) R.plurals.embed_draft_count
                                                else R.plurals.embed_draft_needs_attention,
                                                composer.embeds.size,
                                            )
                                        )
                                    },
                                    leadingIcon = {
                                        Icon(
                                            if (valid) Icons.Outlined.ViewAgenda
                                            else Icons.Outlined.WarningAmber,
                                            null,
                                        )
                                    },
                                    modifier =
                                        Modifier.padding(start = 12.dp).testTag("composer-embeds"),
                                )
                            }
                            AdaptiveComposer(
                                draft = composerDraft,
                                editor = { inputModifier, markdown ->
                                    ComposerInput(
                                        composerDraft,
                                        scope,
                                        ui(
                                            R.string.message_to,
                                            if (direct) channelName else "#$channelName",
                                        ),
                                        onChange = composer::update,
                                        modifier = inputModifier.focusRequester(focusRequester),
                                        markdown = markdown,
                                        onSubmit =
                                            if (appearance.enterToSend) ({ requestSend() })
                                            else null,
                                        onFocusChange = { focused = it },
                                        animationsAllowed = appearance.animations,
                                        // As before: only where everyone can be
                                        // mentioned, never in a direct conversation.
                                        highlightEveryone = !direct && scope.everyoneMessage,
                                    )
                                },
                                actions = {
                                    IconButton(onClick = onEmoji, modifier = Modifier.size(48.dp)) {
                                        Icon(
                                            Icons.Outlined.SentimentSatisfiedAlt,
                                            ui(R.string.emoji_and_stickers),
                                            Modifier.size(22.dp),
                                        )
                                    }
                                    IconButton(
                                        onClick = onGif,
                                        modifier = Modifier.size(48.dp),
                                    ) {
                                        Icon(
                                            Icons.Outlined.GifBox,
                                            ui(R.string.gif_picker),
                                            Modifier.size(24.dp),
                                        )
                                    }
                                    ComposerSendButton(
                                        canSend = composer.canSend,
                                        enabled = composer.unsettled == 0,
                                        busy = composer.unsettled > 0,
                                        onSend = { requestSend() },
                                        onEmbeds = { embedEditor = true },
                                    )
                                },
                            )
                            if (composer.problem.isNotBlank())
                                Text(
                                    composer.problem,
                                    color = MaterialTheme.colorScheme.error,
                                    style = MaterialTheme.typography.labelSmall,
                                    modifier = Modifier.padding(start = 18.dp, bottom = 8.dp),
                                )
                            // A refused message newer typing kept the editor from taking back.
                            if (composer.refusedCount > 0)
                                Row(
                                    Modifier.padding(start = 10.dp, bottom = 4.dp),
                                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    TextButton(onClick = composer::restoreRefused) {
                                        Text(ui(R.string.restore_unsent_message))
                                    }
                                    TextButton(onClick = composer::discardRefused) {
                                        Text(ui(R.string.discard_unsent_message))
                                    }
                                }
                        }
                }
            }
        }
    }
}

/** The reply strip's "Reply to name: text" line for a message in this window. */
private fun AccountScope.replyLine(row: FfiTimelineItem.Message): String {
    val item = messageItem(row)
    val author =
        if (item.personAuthor) memberName(item.authorId) ?: ui(R.string.someone) else item.author
    return ui(R.string.reply_to_1_s_2_s, author, snippetText(row.message.snippet(row.content)))
}
