@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStoreOwner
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
    session: FfiSession,
    channelId: String,
    target: FfiMessageTarget,
    originalContent: String,
    hasNonTextContent: Boolean,
    onDismiss: () -> Unit,
    viewModelStoreOwner: ViewModelStoreOwner,
    resourceVersion: ULong = 0uL,
    embedEditor:
        @Composable
        (List<FfiEmbedInput>?, Boolean, (List<FfiEmbedInput>?) -> Unit) -> Unit =
        { _, _, _ ->
        },
) =
    key(session, channelId, target) {
        SdkEditMessageForm(
            session,
            channelId,
            target,
            originalContent,
            hasNonTextContent,
            onDismiss,
            viewModelStoreOwner,
            resourceVersion,
            embedEditor,
        )
    }

@Composable
private fun SdkEditMessageForm(
    session: FfiSession,
    channelId: String,
    target: FfiMessageTarget,
    originalContent: String,
    hasNonTextContent: Boolean,
    onDismiss: () -> Unit,
    viewModelStoreOwner: ViewModelStoreOwner,
    resourceVersion: ULong,
    embedEditor:
        @Composable
        (List<FfiEmbedInput>?, Boolean, (List<FfiEmbedInput>?) -> Unit) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val factory =
        remember(session, target) {
            object : ViewModelProvider.Factory {
                override fun <T : ViewModel> create(modelClass: Class<T>): T {
                    @Suppress("UNCHECKED_CAST")
                    return MessageEditFields(session) as T
                }
            }
        }
    val retained: MessageEditFields =
        viewModel(viewModelStoreOwner, "edit/$channelId/$target", factory)
    require(retained.session === session) { "edit store must belong to the original session" }
    var draft by retained.draft
    var loaded by retained.loaded
    var localId by retained.localId
    var replacement by retained.replacement
    fun dismiss() {
        // Closing a waiter does not prove whether its original admission committed. Retain the
        // captured fields and ID so reopening checks that attempt before another edit can be sent.
        if (localId == null) retained.clear()
        onDismiss()
    }
    fun admitted() {
        retained.clear()
        onDismiss()
    }
    var busy by remember { mutableStateOf(false) }
    var failed by remember { mutableStateOf(false) }
    val catalog by rememberComposerCatalog(session)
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
    LaunchedEffect(session, channelId, target) {
        if (!loaded)
            try {
                draft = session.decodeComposerMentions(originalContent).nativeDraft()
                loaded = true
            } catch (_: Exception) {
                failed = true
            }
        // Recreation can cancel an enqueue waiter. The original ID is never regenerated here.
        if (localId != null) check()
    }
    fun save() {
        if (!loaded || busy || localId != null || !draft.text.validUnicode()) return
        val content = encodeComposerMentions(draft.text, draft.sdkMentions())
        val id = UUID.randomUUID().toString()
        val operation = FfiOperationKind.Edit(target, content, replacement)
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
    ModalBottomSheet(onDismissRequest = ::dismiss) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(ui(R.string.edit_message), style = MaterialTheme.typography.titleLarge)
            val editable = loaded && !busy && localId == null
            if (editable)
                SdkComposerSuggestions(
                    session,
                    channelId,
                    draft,
                    analysis,
                    catalog,
                    resourceVersion = resourceVersion,
                    onMention = { query, person ->
                        draft =
                            draft.insertSdk(
                                query,
                                if (person.target == FfiMentionTarget.Everyone) "@everyone"
                                else "@${person.name}",
                                person,
                            )
                    },
                    onEmoji = { query, emoji ->
                        draft = SdkComposerDraft(text = draft).pickEmoji(emoji, query).text
                    },
                )
            NativeComposerInput(
                draft,
                session to target,
                ui(R.string.message),
                { draft = it },
                stickers =
                    composerStickers(draft.text, entries.associate { it.name to it.id }, preview),
                markdown = preview,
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
                modifier = Modifier.fillMaxWidth(),
                inputTag = "edit-message-input",
                enabled = editable,
            )
            embedEditor(replacement, editable) { if (editable) replacement = it }
            if (failed)
                Text(
                    ui(
                        if (localId != null) R.string.sdk_composer_reconcile_needed
                        else R.string.edit_message_save_failed
                    ),
                    color = MaterialTheme.colorScheme.error,
                )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(onClick = ::dismiss) { Text(ui(R.string.close)) }
                if (localId != null)
                    TextButton(onClick = ::check, enabled = !busy) {
                        Text(ui(R.string.sdk_composer_check_send))
                    }
                else
                    Button(
                        onClick = ::save,
                        enabled = loaded && !busy && (draft.text.isNotBlank() || hasNonTextContent),
                    ) {
                        Text(ui(R.string.save))
                    }
            }
        }
    }
}

/** Typed native form values only; no durable draft, operation mirror or attachment ownership. */
private class MessageEditFields(val session: FfiSession) : ViewModel() {
    val draft = mutableStateOf(ComposerDraft())
    val loaded = mutableStateOf(false)
    val localId = mutableStateOf<String?>(null)
    val replacement = mutableStateOf<List<FfiEmbedInput>?>(null)

    fun clear() {
        draft.value = ComposerDraft()
        loaded.value = false
        localId.value = null
        replacement.value = null
    }
}
