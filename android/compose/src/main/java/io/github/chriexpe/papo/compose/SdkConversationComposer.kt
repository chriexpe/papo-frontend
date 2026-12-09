package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*

/**
 * The route supplies a store retained for this exact session incarnation. A replacement sign-in
 * receives a new store; neither account IDs nor a current-account lookup can retarget this editor.
 */
@Composable
internal fun SdkConversationComposer(
    session: FfiSession,
    channelId: String,
    viewModelStoreOwner: ViewModelStoreOwner,
    reply: FfiMessageTarget?,
    onReplyConsumed: () -> Unit,
    onOpenReply: (FfiMessageTarget) -> Unit,
    onRecord: ((FfiOutgoingAttachment, Boolean) -> Unit) -> Unit,
    embedEditor:
        @Composable
        (
            List<FfiEmbedInput>,
            List<FfiOutgoingAttachment>,
            (List<FfiEmbedInput>) -> Unit,
            () -> Unit,
        ) -> Unit,
    expressionPicker:
        @Composable
        (
            (FfiEmojiSuggestion) -> Unit,
            (FfiGif) -> Unit,
            (FfiOutgoingAttachment) -> Unit,
            () -> Unit,
        ) -> Unit,
    attachmentEditor:
        @Composable
        (FfiOutgoingAttachment, (FfiOutgoingAttachment) -> Unit, () -> Unit) -> Unit =
        { input, apply, dismiss ->
            SdkImageAttachmentOptions(session, input, apply, dismiss)
        },
    placeholder: String = ui(R.string.message),
    enabled: Boolean = true,
    enterToSend: Boolean = false,
    animationsAllowed: Boolean = true,
    resourceVersion: ULong = 0uL,
) {
    val context = LocalContext.current
    val factory =
        remember(session, channelId) {
            object : ViewModelProvider.Factory {
                override fun <T : ViewModel> create(modelClass: Class<T>): T {
                    @Suppress("UNCHECKED_CAST")
                    return SdkComposerViewModel(
                        session,
                        channelId,
                        context.applicationContext.contentResolver,
                    )
                        as T
                }
            }
        }
    val model: SdkComposerViewModel = viewModel(viewModelStoreOwner, "composer/$channelId", factory)
    require(model.session === session && model.channelId == channelId) {
        "composer store must belong to the original session"
    }
    LaunchedEffect(model, model.ready, reply) {
        if (model.ready && reply != null) {
            model.edit(model.editor.value.copy(reply = reply))
            onReplyConsumed()
        }
    }
    val catalog by rememberComposerCatalog(session)
    val catalogView = remember(catalog) { catalog?.snapshot() }
    val entries = catalogView?.emojis.orEmpty()
    val value = model.editor.value
    val analysis = remember(value.text) { value.text.sdkAnalysis() }
    val everyone =
        remember(session, channelId, resourceVersion) {
            runCatching {
                    session.mentionSuggestions(channelId, "everyone").any {
                        it.target == FfiMentionTarget.Everyone
                    }
                }
                .getOrDefault(false)
        }
    val preview = remember(analysis, everyone) { analysis.nativePreview(everyone) }
    val stickers =
        remember(value.text.text, entries, preview) {
            composerStickers(value.text.text, entries.associate { it.name to it.id }, preview)
        }
    var embedsOpen by remember(model) { mutableStateOf(false) }
    var expressionsOpen by remember(model) { mutableStateOf(false) }
    var selectedAttachment by remember(model) { mutableStateOf<String?>(null) }
    val canEdit = enabled && model.ready
    val canSend =
        canEdit &&
            value.hasContent &&
            value.text.text.validUnicode() &&
            value.attachments.none { it.problem != null } &&
            model.adding == 0 &&
            model.submission == null
    val send = { model.send(catalog) }
    Column {
        SdkComposerRecovery(model)
        if (!model.ready) {
            Row(
                Modifier.fillMaxWidth().padding(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (model.busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                else TextButton(onClick = model::load) { Text(ui(R.string.retry)) }
                Text(ui(R.string.loading), Modifier.padding(start = 12.dp))
            }
        }
        SdkComposerSuggestions(
            session,
            channelId,
            value.text,
            analysis,
            catalog,
            resourceVersion = resourceVersion,
            onMention = { query, person ->
                model.edit(
                    value.copy(
                        text =
                            value.text.insertSdk(
                                query,
                                if (person.target == FfiMentionTarget.Everyone) "@everyone"
                                else "@${person.name}",
                                person,
                            ),
                        gif = null,
                    )
                )
            },
            onEmoji = { query, emoji -> model.edit(value.pickEmoji(emoji, query)) },
        )
        GlassPill(Modifier.fillMaxWidth(), radius = 28) {
            Column {
                if (value.attachments.isNotEmpty())
                    SdkPendingAttachments(
                        session,
                        value.attachments,
                        edit = { selectedAttachment = it },
                        remove = { key ->
                            model.edit(
                                model.editor.value.copy(
                                    attachments =
                                        model.editor.value.attachments.filterNot { it.key == key }
                                )
                            )
                        },
                    )
                if (value.embeds.isNotEmpty())
                    TextButton(onClick = { embedsOpen = true }, enabled = canEdit) {
                        Icon(Icons.Outlined.ViewAgenda, null, Modifier.size(18.dp))
                        Text(
                            ui(R.string.sdk_composer_embed_count, value.embeds.size),
                            Modifier.padding(start = 8.dp),
                        )
                    }
                value.reply?.let { target ->
                    Row(
                        Modifier.testTag("composer-reply").padding(start = 16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(Icons.Outlined.Reply, null, Modifier.size(18.dp))
                        Column(
                            Modifier.weight(1f).clickable { onOpenReply(target) }.padding(8.dp)
                        ) {
                            Text(
                                ui(R.string.reply_to_message),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.labelMedium,
                            )
                            Text(
                                ui(R.string.sdk_reply_notification_limit),
                                style = MaterialTheme.typography.labelSmall,
                            )
                        }
                        IconButton(
                            onClick = { model.edit(value.copy(reply = null)) },
                            enabled = canEdit,
                        ) {
                            Icon(Icons.Outlined.Close, ui(R.string.cancel_reply))
                        }
                    }
                }
                AdaptiveComposer(
                    value.text,
                    editor = { modifier, markdown ->
                        NativeComposerInput(
                            value.text,
                            session to catalogView?.revision,
                            placeholder,
                            onChange = { next ->
                                model.edit(
                                    model.editor.value.copy(
                                        text = next,
                                        gif =
                                            model.editor.value.gif?.takeIf { next.text == it.url },
                                    )
                                )
                            },
                            stickers = stickers,
                            markdown = markdown,
                            highlightEveryone = false,
                            loadDrawable = { id, pixels ->
                                entries
                                    .firstOrNull { it.id == id }
                                    ?.let {
                                        sdkMediaDrawable(
                                            context,
                                            SdkMediaInput.Source(session, it.source),
                                            pixels,
                                        )
                                    }
                            },
                            modifier = modifier,
                            enabled = canEdit,
                            animationsAllowed = animationsAllowed,
                            onSubmit = if (enterToSend && canSend && !model.busy) send else null,
                        )
                    },
                    actions = {
                        SdkAttachmentActions(
                            model,
                            canEdit,
                            onRecord = {
                                onRecord { input, sendNow ->
                                    model.adoptAttachment(input)
                                    if (sendNow) model.send(catalog)
                                }
                            },
                        )
                        IconButton(onClick = { expressionsOpen = true }, enabled = canEdit) {
                            Icon(Icons.Outlined.EmojiEmotions, ui(R.string.emoji_and_stickers))
                        }
                        ComposerSendButton(
                            canSend,
                            canEdit && !model.busy,
                            model.busy || model.adding > 0,
                            send,
                            { embedsOpen = true },
                        )
                    },
                    markdown = preview,
                )
                if (value.copying)
                    Text(
                        ui(R.string.sdk_composer_copying),
                        Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
                        style = MaterialTheme.typography.labelSmall,
                    )
            }
        }
    }
    if (embedsOpen)
        embedEditor(
            value.embeds,
            value.attachments.map { it.input },
            {
                model.edit(model.editor.value.copy(embeds = it))
                embedsOpen = false
            },
            { embedsOpen = false },
        )
    if (expressionsOpen)
        expressionPicker(
            { model.edit(model.editor.value.pickEmoji(it)) },
            { gif ->
                val before = model.editor.value
                val onlyGif = before.text.text.isBlank()
                val text =
                    if (onlyGif) ComposerDraft(TextFieldValue(gif.url, TextRange(gif.url.length)))
                    else before.text.insertSdk(null, gif.url)
                model.edit(before.copy(text = text, gif = gif.takeIf { onlyGif }))
                expressionsOpen = false
            },
            {
                model.adoptAttachment(it)
                expressionsOpen = false
            },
            { expressionsOpen = false },
        )
    value.attachments
        .firstOrNull { it.key == selectedAttachment }
        ?.let { attachment ->
            attachmentEditor(
                attachment.input,
                { replacement ->
                    val current = model.editor.value
                    if (current.attachments.any { it.key == attachment.key })
                        model.edit(
                            current.copy(
                                attachments =
                                    current.attachments.map {
                                        if (it.key == attachment.key) it.copy(input = replacement)
                                        else it
                                    }
                            )
                        )
                    else if (!sameComposerSource(replacement.payload, attachment.input.payload))
                        releaseComposerAttachments(listOf(replacement))
                    selectedAttachment = null
                },
                { selectedAttachment = null },
            )
        }
}

@Composable
private fun SdkComposerRecovery(model: SdkComposerViewModel) {
    var confirmRestore by remember(model) { mutableStateOf(false) }
    val error = model.error
    if (error != null)
        Text(
            ui(error),
            Modifier.padding(horizontal = 12.dp, vertical = 6.dp).testTag("composer-error"),
            color = MaterialTheme.colorScheme.error,
            style = MaterialTheme.typography.bodySmall,
        )
    if (model.submission != null && !model.busy) {
        Row {
            if (model.canRestoreSubmission) {
                TextButton(
                    onClick = {
                        if (model.editor.value.hasContent) confirmRestore = true
                        else model.restoreSubmission()
                    }
                ) {
                    Text(ui(R.string.sdk_composer_restore))
                }
                TextButton(onClick = model::discardSubmission) { Text(ui(R.string.discard)) }
            } else
                TextButton(onClick = model::reconcile) {
                    Text(ui(R.string.sdk_composer_check_send))
                }
        }
    }
    if (confirmRestore)
        AlertDialog(
            onDismissRequest = { confirmRestore = false },
            title = { Text(ui(R.string.sdk_composer_restore)) },
            text = { Text(ui(R.string.sdk_composer_restore_confirm)) },
            confirmButton = {
                TextButton(
                    onClick = {
                        confirmRestore = false
                        model.restoreSubmission()
                    }
                ) {
                    Text(ui(R.string.sdk_composer_restore))
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmRestore = false }) { Text(ui(R.string.cancel)) }
            },
        )
}
