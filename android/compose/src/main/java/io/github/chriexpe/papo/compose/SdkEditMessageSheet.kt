@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch

/**
 * Text-only edit of the captured target. Null embeds preserves protected custom media. The form's
 * saved native state must live inside the same exact-session route as its conversation composer.
 */
@Composable
internal fun SdkEditMessageSheet(
    owner: SdkSessionOwner,
    channelId: String,
    target: FfiMessageTarget,
    originalContent: String,
    hasNonTextContent: Boolean,
    onDismiss: () -> Unit,
    resourceVersion: ULong = 0uL,
    original: FfiMessage? = null,
) =
    key(owner, channelId, target) {
        val session = owner.session
        val context = LocalContext.current
        val scope = rememberSdkSurfaceScope(owner)
        val factory =
            remember(session, target) {
                object : ViewModelProvider.Factory {
                    override fun <T : ViewModel> create(modelClass: Class<T>): T {
                        @Suppress("UNCHECKED_CAST")
                        return MessageEditFields(owner) as T
                    }
                }
            }
        val retained: MessageEditFields = viewModel(owner, "edit/$channelId/$target", factory)
        require(retained.session === session) { "edit store must belong to the original session" }
        var draft by retained.draft
        var loaded by retained.loaded
        var localId by retained.localId
        fun dismiss() {
            // Closing a waiter does not prove whether its original admission committed. Retain the
            // captured fields and ID so reopening checks that attempt before another edit can be
            // sent.
            if (localId == null) retained.clear()
            onDismiss()
        }
        fun admitted() {
            retained.clear()
            onDismiss()
        }
        val focus = remember { FocusRequester() }
        val keyboard = LocalSoftwareKeyboardController.current
        var busy by remember { mutableStateOf(false) }
        var failed by remember { mutableStateOf(false) }
        val catalog by rememberSdkEmojiCatalog(owner)
        val entries = remember(catalog) { catalog?.snapshot()?.emojis.orEmpty() }
        val analysis = remember(draft) { draft.sdkAnalysis() }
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
        suspend fun reconcile(id: String) {
            session.outgoing().use {
                when (it.reconcileAdmission(id)) {
                    FfiAdmissionOutcome.ADMITTED -> admitted()
                    FfiAdmissionOutcome.NOT_ADMITTED -> {
                        localId = null
                        failed = true
                    }
                }
            }
        }
        fun check() {
            val id = localId ?: return
            if (busy) return
            busy = true
            scope.launch {
                try {
                    reconcile(id)
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    failed = true
                } finally {
                    busy = false
                }
            }
        }
        DisposableEffect(scope, session, channelId, target) {
            val job = scope.launch {
                if (!loaded)
                    try {
                        val pending = original?.let {
                            session.messagePresentation(it, null).pending
                        }
                        val content =
                            (pending?.kind as? FfiOperationKind.Edit)?.content ?: originalContent
                        draft = session.decodeComposerMentions(content).nativeDraft()
                        loaded = true
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        failed = true
                    }
                // Recreation can cancel an enqueue waiter. The original ID is never regenerated.
                if (localId != null) check()
            }
            onDispose { job.cancel() }
        }
        LaunchedEffect(loaded) {
            if (loaded) {
                withFrameNanos {}
                focus.requestFocus()
                keyboard?.show()
            }
        }
        fun save() {
            if (!loaded || busy || localId != null || !draft.text.validUnicode()) return
            val content = encodeComposerMentions(draft.text, draft.sdkMentions())
            val id = UUID.randomUUID().toString()
            val operation = FfiOperationKind.Edit(target, content, null)
            localId = id
            busy = true
            failed = false
            scope.launch(start = CoroutineStart.UNDISPATCHED) {
                try {
                    session.outgoing().use { it.enqueue(channelId, id, operation, nowMicros()) }
                    admitted()
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    failed = true
                    try {
                        reconcile(id)
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        /* Keep the captured ID for an explicit status check. */
                    }
                } finally {
                    busy = false
                }
            }
        }
        ModalBottomSheet(
            onDismissRequest = { if (!busy) dismiss() },
            sheetState =
                rememberModalBottomSheetState(
                    skipPartiallyExpanded = true,
                    confirmValueChange = { !busy },
                ),
        ) {
            Column(
                Modifier.fillMaxWidth()
                    .imePadding()
                    .heightIn(max = 560.dp)
                    .padding(horizontal = 20.dp)
                    .padding(bottom = 20.dp)
                    .testTag("edit-message-sheet"),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(ui(R.string.edit_message), style = MaterialTheme.typography.titleLarge)
                val editable = loaded && !busy && localId == null
                Column(
                    Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (!loaded && !failed) LinearProgressIndicator(Modifier.fillMaxWidth())
                    if (loaded) {
                        Text(
                            ui(R.string.message),
                            style = MaterialTheme.typography.labelLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Surface(
                            shape = MaterialTheme.shapes.medium,
                            color = MaterialTheme.colorScheme.surfaceContainerLow,
                            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline),
                            modifier = Modifier.fillMaxWidth().testTag("edit-message-field"),
                        ) {
                            NativeComposerInput(
                                draft,
                                retained,
                                ui(R.string.message),
                                { draft = it },
                                stickers =
                                    composerStickers(
                                        draft.text,
                                        entries.associate { it.name to it.id },
                                        preview,
                                    ),
                                markdown = preview,
                                highlightEveryone = false,
                                loadDrawable = { id, pixels ->
                                    entries
                                        .firstOrNull { it.id == id }
                                        ?.let {
                                            sdkMediaDrawable(
                                                context,
                                                SdkMediaInput.Source(owner, it.source),
                                                pixels,
                                            )
                                        }
                                },
                                modifier =
                                    Modifier.fillMaxWidth()
                                        .heightIn(min = 104.dp)
                                        .focusRequester(focus),
                                inputTag = "edit-message-input",
                                enabled = editable,
                            )
                        }
                        if (editable)
                            SdkComposerSuggestions(
                                owner,
                                channelId,
                                draft,
                                analysis,
                                catalog,
                                resourceVersion,
                                onMention = { query, person ->
                                    draft =
                                        draft.insertSdk(
                                            query,
                                            if (person.target == FfiMentionTarget.Everyone)
                                                "@everyone"
                                            else "@${person.name}",
                                            person,
                                        )
                                },
                                onEmoji = { query, emoji ->
                                    draft =
                                        SdkComposerDraft(text = draft).pickEmoji(emoji, query).text
                                },
                            )
                    }
                    if (failed)
                        Text(
                            ui(
                                if (localId != null) R.string.sdk_composer_reconcile_needed
                                else R.string.edit_message_save_failed
                            ),
                            color = MaterialTheme.colorScheme.error,
                        )
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    TextButton(enabled = !busy, onClick = ::dismiss) { Text(ui(R.string.cancel)) }
                    Spacer(Modifier.width(8.dp))
                    if (localId != null)
                        TextButton(onClick = ::check, enabled = !busy) {
                            Text(ui(R.string.sdk_composer_check_send))
                        }
                    else
                        Button(
                            onClick = ::save,
                            enabled = editable && (draft.text.isNotBlank() || hasNonTextContent),
                            modifier = Modifier.testTag("edit-message-save"),
                        ) {
                            if (busy)
                                CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                            else Text(ui(R.string.save))
                        }
                }
            }
        }
    }

/** Typed native form values only; no durable draft, operation mirror or attachment ownership. */
private class MessageEditFields(owner: SdkSessionOwner) : ViewModel(owner.childScope()) {
    val session = owner.session
    val draft = mutableStateOf(ComposerDraft())
    val loaded = mutableStateOf(false)
    val localId = mutableStateOf<String?>(null)

    fun clear() {
        draft.value = ComposerDraft()
        loaded.value = false
        localId.value = null
    }
}
