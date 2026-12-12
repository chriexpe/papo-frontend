package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOperationKind
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.launch

/**
 * Replaces a sent message's complete custom-card list, its text as it is. The SDK derives the list
 * from the message (`editableCustomEmbeds`) and refuses it whole when a card holds media it can't
 * send again, so a partial list never deletes a card; the edit goes through the SDK's outbox.
 */
@Composable
internal fun EditMessageEmbeds(
    scope: AccountScope,
    channelId: String,
    message: MessageItem,
    initialIndex: Int,
    onDismiss: () -> Unit,
) {
    val keyboard = LocalSoftwareKeyboardController.current
    val cards =
        remember(message.id) {
            runCatching { message.message?.editableCustomEmbeds() }
                .getOrNull()
                ?.takeIf { it.isNotEmpty() }
        }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    if (cards == null) {
        AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(ui(R.string.embed_editor_title)) },
            text = { Text(ui(R.string.embed_protected_edit)) },
            confirmButton = { TextButton(onClick = onDismiss) { Text(ui(R.string.cancel)) } },
        )
        return
    }
    fun save(next: List<FfiEmbedInput>) {
        if (next == cards) {
            onDismiss()
            return
        }
        if (busy) return
        busy = true
        error = ""
        keyboard?.hide()
        scope.work.launch {
            try {
                scope.session
                    .outgoing()
                    .enqueue(
                        channelId,
                        UUID.randomUUID().toString(),
                        FfiOperationKind.Edit(
                            FfiMessageTarget.Remote(message.id),
                            message.source,
                            next,
                        ),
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
    EmbedDraftEditor(
        cards,
        emptyList(),
        onApply = ::save,
        onDismiss = { if (!busy) onDismiss() },
        initialIndex = initialIndex,
        saving = busy,
        saveError = error,
        editingMessage = true,
    )
}
