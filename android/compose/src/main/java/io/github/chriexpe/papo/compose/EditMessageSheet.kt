@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOperationKind
import com.papo.sdk.generated.encodeComposerMentions
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.launch

/**
 * Editing has its own bound draft; it never replaces the unsent chat composer. The text is decoded
 * with its mentions named, and Save queues the edit in the SDK's outbox, which applies it even if
 * the app closes. Embeds are left as they are.
 */
@Composable
internal fun EditMessageSheet(
    scope: AccountScope,
    channelId: String,
    message: MessageItem,
    onDismiss: () -> Unit,
) {
    val accountKey = "${scope.account.serverId}/${scope.account.userId}/${message.id}"
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    var draft by
        rememberSaveable(accountKey, stateSaver = ComposerDraft.Saver) {
            mutableStateOf(ComposerDraft())
        }
    var loaded by rememberSaveable(accountKey) { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    LaunchedEffect(accountKey) {
        if (!loaded)
            try {
                draft =
                    ComposerDraft.fromDecoded(scope.session.decodeComposerMentions(message.source))
                loaded = true
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                error = ui(R.string.edit_message_load_failed)
            }
    }
    LaunchedEffect(loaded) {
        if (loaded) {
            withFrameNanos {}
            focus.requestFocus()
            keyboard?.show()
        }
    }
    val canSave = loaded && !busy && (draft.text.isNotBlank() || message.hasMedia)
    fun save() {
        if (!canSave) return
        busy = true
        error = ""
        scope.work.launch {
            try {
                val bindings =
                    draft.mentions.filter { it.valid(draft.text) }.map { it.binding(draft.text) }
                val content = encodeComposerMentions(draft.text, bindings)
                scope.session
                    .outgoing()
                    .enqueue(
                        channelId,
                        UUID.randomUUID().toString(),
                        FfiOperationKind.Edit(FfiMessageTarget.Remote(message.id), content, null),
                        nowMicros(),
                    )
                onDismiss()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                error = ui(R.string.edit_message_save_failed)
            } finally {
                busy = false
            }
        }
    }
    ModalBottomSheet(
        onDismissRequest = { if (!busy) onDismiss() },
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
            Column(
                Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (!loaded && error.isEmpty()) LinearProgressIndicator(Modifier.fillMaxWidth())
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
                        // Enter keeps a newline here even with Enter-to-send in the chat composer.
                        ComposerInput(
                            draft,
                            scope,
                            ui(R.string.message),
                            { draft = it },
                            Modifier.fillMaxWidth().heightIn(min = 104.dp).focusRequester(focus),
                            inputTag = "edit-message-input",
                            enabled = !busy,
                        )
                    }
                    if (!busy) ComposerSuggestions(draft, scope, channelId) { draft = it }
                }
                if (error.isNotEmpty()) Text(error, color = MaterialTheme.colorScheme.error)
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(enabled = !busy, onClick = onDismiss) { Text(ui(R.string.cancel)) }
                Spacer(Modifier.width(8.dp))
                Button(
                    enabled = canSave,
                    onClick = ::save,
                    modifier = Modifier.testTag("edit-message-save"),
                ) {
                    Text(ui(R.string.save))
                }
            }
        }
    }
}
