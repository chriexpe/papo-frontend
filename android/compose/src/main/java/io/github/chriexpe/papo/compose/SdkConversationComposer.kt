package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.papo.sdk.generated.*

/**
 * Native sheets are supplied by the account route; each callback retains this original composer.
 */
internal class SdkComposerSheets(
    val emoji: @Composable ((FfiEmojiSuggestion) -> Unit, () -> Unit, Modifier) -> Unit,
    val gif: @Composable ((FfiGif) -> Unit, (FfiOutgoingAttachment) -> Unit, () -> Unit) -> Unit,
    val embeds:
        @Composable
        (
            List<FfiEmbedInput>,
            List<FfiOutgoingAttachment>,
            (List<FfiEmbedInput>) -> Unit,
            () -> Unit,
        ) -> Unit,
)

/** Original native composer geometry. Its only durable owner is the retained SDK ComposerEditor. */
@Composable
internal fun SdkConversationComposer(
    model: SdkComposerViewModel,
    sheets: SdkComposerSheets,
    placeholder: String,
    enabled: Boolean,
    resourceVersion: ULong,
    onOpenReply: (FfiMessageTarget) -> Unit,
    uiState: SdkComposerUi,
    replyLabel: String? = null,
    typingNames: List<String> = emptyList(),
    typingPhrase: String = "",
    requestFocus: Int = 0,
) {
    val session = model.session
    val context = LocalContext.current
    val appearance = LocalClientPreferences.current
    val dimensions = LocalUiDimensions.current
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    val nativeView = LocalView.current
    val density = LocalDensity.current
    val ime = WindowInsets.ime
    val requester = remember(model) { FocusRequester() }
    val catalog by rememberSdkEmojiCatalog(model.owner)
    val catalogView = remember(catalog) { catalog?.snapshot() }
    val entries = catalogView?.emojis.orEmpty()
    val value = model.editor.value
    val analysis = remember(value.text) { value.text.sdkAnalysis() }
    val everyone =
        remember(session, resourceVersion) {
            runCatching {
                    session.mentionSuggestions(model.channelId, "everyone").any {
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
    var focused by remember(model) { mutableStateOf(false) }
    // Desktop preserves the same native switch until the backend stores notify_reply.
    var notifyReply by
        rememberSaveable(model.pickerOwnerKey, value.reply) {
            mutableStateOf(appearance.replyNotifications)
        }
    val covered = uiState.covered
    BackHandler(uiState.emojiOpen) {
        if (
            ViewCompat.getRootWindowInsets(nativeView)?.isVisible(WindowInsetsCompat.Type.ime()) ==
                true || ime.getBottom(density) > 0
        ) {
            keyboard?.hide()
            focus.clearFocus()
        } else uiState.emojiOpen = false
    }
    LaunchedEffect(model, requestFocus) {
        if (requestFocus > 0 && !uiState.recording) {
            uiState.emojiOpen = false
            uiState.gifOpen = false
            withFrameNanos {}
            requester.requestFocus()
            keyboard?.show()
        }
    }
    val canEdit = enabled && model.ready
    val canSend =
        canEdit &&
            !model.busy &&
            model.adding == 0 &&
            model.submission == null &&
            value.hasContent &&
            value.text.text.validUnicode() &&
            value.attachments.none { it.problem != null }
    fun send() {
        if (canEdit && !uiState.recording) model.send(catalog)
    }
    fun hideKeyboard() {
        focus.clearFocus()
        keyboard?.hide()
    }
    Column {
        SdkComposerRecovery(model)
        if (!model.ready)
            Row(
                Modifier.fillMaxWidth().padding(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (model.busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                else TextButton(onClick = model::load) { Text(ui(R.string.retry)) }
                Text(ui(R.string.loading), Modifier.padding(start = 12.dp))
            }
        if (focused && !uiState.recording && !uiState.emojiOpen && !uiState.gifOpen)
            SdkComposerSuggestions(
                model.owner,
                model.channelId,
                value.text,
                analysis,
                catalog,
                resourceVersion,
                onMention = { query, person ->
                    val current = model.editor.value
                    model.edit(
                        current.copy(
                            text =
                                current.text.insertSdk(
                                    query,
                                    if (person.target == FfiMentionTarget.Everyone) "@everyone"
                                    else "@${person.name}",
                                    person,
                                ),
                            gif = null,
                        )
                    )
                },
                onEmoji = { query, choice ->
                    model.edit(model.editor.value.pickEmoji(choice, query))
                },
            )
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(dimensions.composerGap),
            verticalAlignment = Alignment.Bottom,
        ) {
            SdkAttachmentActions(
                model,
                canEdit && !uiState.recording && !model.busy,
                onRecord = {
                    hideKeyboard()
                    uiState.recording = true
                },
                modifier = Modifier.zIndex(1f),
            )
            Column(Modifier.weight(1f)) {
                TypingIndicator(typingNames, typingPhrase)
                GlassPill(radius = 28) {
                    if (uiState.recording)
                        SdkRecordingComposer(
                            model,
                            onClose = { uiState.recording = false },
                            onReady = { input, sendNow ->
                                val adopted = model.adoptRecording(input)
                                uiState.recording = false
                                if (adopted && sendNow && !model.owner.isRetiring)
                                    model.send(catalog)
                            },
                        )
                    else
                        Column {
                            SdkPendingAttachments(
                                model.owner,
                                value.attachments,
                                enabled = canEdit,
                                edit = {
                                    hideKeyboard()
                                    uiState.selectedAttachment = it
                                },
                                remove = { key ->
                                    val current = model.editor.value
                                    model.edit(
                                        current.copy(
                                            attachments =
                                                current.attachments.filterNot { it.key == key }
                                        )
                                    )
                                },
                            )
                            if (value.embeds.isNotEmpty())
                                AssistChip(
                                    onClick = {
                                        hideKeyboard()
                                        uiState.embedsOpen = true
                                    },
                                    enabled = canEdit,
                                    label = {
                                        Text(
                                            ui(R.string.sdk_composer_embed_count, value.embeds.size)
                                        )
                                    },
                                    leadingIcon = { Icon(Icons.Outlined.ViewAgenda, null) },
                                    modifier =
                                        Modifier.padding(start = 14.dp).testTag("composer-embeds"),
                                )
                            value.reply?.let { target ->
                                ComposerReplyBar(
                                    replyLabel ?: ui(R.string.reply_to_message),
                                    notifyReply,
                                    onOpen = { onOpenReply(target) },
                                    onNotify = { notifyReply = it },
                                    onClose = { model.edit(model.editor.value.copy(reply = null)) },
                                )
                            }
                            AdaptiveComposer(
                                value.text,
                                editor = { modifier, markdown ->
                                    NativeComposerInput(
                                        value.text,
                                        model,
                                        placeholder,
                                        onChange = { next ->
                                            val current = model.editor.value
                                            model.edit(
                                                current.copy(
                                                    text = next,
                                                    gif =
                                                        current.gif?.takeIf { next.text == it.url },
                                                )
                                            )
                                            if (next.text != current.text.text)
                                                runCatching {
                                                    session.reportTyping(model.channelId)
                                                }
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
                                                        SdkMediaInput.Source(
                                                            model.owner,
                                                            it.source,
                                                        ),
                                                        pixels,
                                                    )
                                                }
                                        },
                                        modifier = modifier.focusRequester(requester),
                                        onFocusChange = { focused = it },
                                        animationsAllowed = appearance.animations && !covered,
                                        enabled = canEdit,
                                        onSubmit = if (appearance.enterToSend) ::send else null,
                                    )
                                },
                                actions = {
                                    IconButton(
                                        onClick = { uiState.emojiOpen = true },
                                        enabled = canEdit && !model.busy,
                                        modifier = Modifier.size(48.dp),
                                    ) {
                                        Icon(
                                            Icons.Outlined.SentimentSatisfiedAlt,
                                            ui(R.string.emoji_and_stickers),
                                            Modifier.size(22.dp),
                                        )
                                    }
                                    IconButton(
                                        onClick = {
                                            hideKeyboard()
                                            uiState.gifOpen = true
                                        },
                                        enabled = canEdit && !model.busy,
                                        modifier = Modifier.size(48.dp),
                                    ) {
                                        Icon(
                                            Icons.Outlined.GifBox,
                                            ui(R.string.gif_picker),
                                            Modifier.size(24.dp),
                                        )
                                    }
                                    ComposerSendButton(
                                        canSend,
                                        canEdit && !model.busy,
                                        model.busy || model.adding > 0,
                                        ::send,
                                        {
                                            hideKeyboard()
                                            uiState.embedsOpen = true
                                        },
                                    )
                                },
                                markdown = preview,
                            )
                            if (model.adding > 0 || value.copying)
                                Row(
                                    Modifier.padding(horizontal = 18.dp, vertical = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    CircularProgressIndicator(
                                        Modifier.size(16.dp),
                                        strokeWidth = 2.dp,
                                    )
                                    Spacer(Modifier.width(8.dp))
                                    Text(
                                        ui(R.string.preparing_attachments),
                                        style = MaterialTheme.typography.labelMedium,
                                    )
                                }
                        }
                }
            }
        }
    }
    if (uiState.gifOpen)
        sheets.gif(
            { gif ->
                val current = model.editor.value
                val onlyGif = current.text.text.isBlank()
                val text =
                    if (onlyGif) ComposerDraft(TextFieldValue(gif.url, TextRange(gif.url.length)))
                    else current.text.insertSdk(null, gif.url)
                model.edit(current.copy(text = text, gif = gif.takeIf { onlyGif }))
                uiState.gifOpen = false
            },
            {
                model.adoptAttachment(it)
                uiState.gifOpen = false
            },
            { uiState.gifOpen = false },
        )
    if (uiState.embedsOpen)
        sheets.embeds(
            value.embeds,
            value.attachments.map { it.input },
            {
                model.edit(model.editor.value.copy(embeds = it))
                uiState.embedsOpen = false
            },
            { uiState.embedsOpen = false },
        )
    value.attachments
        .firstOrNull { it.key == uiState.selectedAttachment }
        ?.let { attachment ->
            SdkAttachmentOptions(
                session,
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
                    uiState.selectedAttachment = null
                },
                { uiState.selectedAttachment = null },
            )
        }
}
