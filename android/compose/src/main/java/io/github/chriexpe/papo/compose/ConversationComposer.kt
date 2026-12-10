package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import com.papo.sdk.ComposerAdmission
import com.papo.sdk.ComposerEditor
import com.papo.sdk.ComposerSave
import com.papo.sdk.ComposerSubmission
import com.papo.sdk.generated.FfiDraftBody
import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOutgoingMessage
import com.papo.sdk.generated.encodeComposerMentions
import com.papo.sdk.generated.parseMessageContent
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How long typing settles before the draft is saved; the capture is taken at the edit itself. */
private const val AUTOSAVE_DELAY_MS = 400L

/**
 * One conversation's composer: the native editor value (text, selection, IME, mention bindings) and
 * its reply target, over the SDK's durable draft and atomic draft-to-outbox admission. The SDK owns
 * the saved draft, the send queue, retries and every uncertain outcome; this holds only what the
 * editor shows and the tickets of sends that have not been settled yet.
 */
@Stable
internal class ConversationComposer(val scope: AccountScope, val channelId: String) :
    AutoCloseable {
    private val native = scope.session.composer(channelId)

    /** The message being replied to, by its backend id; part of the draft. */
    var reply by mutableStateOf<String?>(null)
        private set

    /** Shown under the composer when a send was refused or could not be confirmed. */
    var problem by mutableStateOf("")
        private set

    /** Sends whose admission is not settled yet: their tickets keep the original payload. */
    var unsettled by mutableStateOf(0)
        private set

    val editor =
        ComposerEditor(
            native,
            ComposerDraft(),
            empty = { ComposerDraft() },
            draft = { FfiDraftBody(message(it), it.mentions.map(ComposerMention::userId)) },
            message = ::message,
            restore = { original, payload ->
                reply = (payload.replyTo as? FfiMessageTarget.Remote)?.id
                original
            },
        )

    val draft: ComposerDraft
        get() = editor.value

    private var pendingSave: ComposerSave? = null
    private var saveJob: Job? = null
    private var closed = false

    init {
        scope.work.launch {
            val saved = runCatching { editor.load() }.getOrNull() ?: return@launch
            // Typing that started before the draft arrived wins over the saved one.
            if (closed || editor.value.text.isNotEmpty()) return@launch
            val body = saved.body.message
            val decoded =
                runCatching { scope.session.decodeComposerMentions(body.content) }.getOrNull()
                    ?: return@launch
            editor.edit(ComposerDraft.fromDecoded(decoded))
            reply = (body.replyTo as? FfiMessageTarget.Remote)?.id
        }
    }

    /** Every edit: shown at once, captured for saving before the debounce, typing reported. */
    fun update(next: ComposerDraft) {
        val typed = next.text != editor.value.text && next.text.isNotBlank()
        editor.edit(next)
        problem = ""
        scheduleSave()
        if (typed) runCatching { scope.session.reportTyping(channelId) }
    }

    fun replyTo(messageId: String?) {
        reply = messageId
        editor.edit(editor.value)
        scheduleSave()
    }

    private fun scheduleSave() {
        pendingSave?.close()
        val capture = editor.captureSave()
        pendingSave = capture
        saveJob?.cancel()
        saveJob =
            scope.work.launch {
                delay(AUTOSAVE_DELAY_MS)
                if (pendingSave !== capture) return@launch
                pendingSave = null
                try {
                    editor.save(capture, nowMicros())
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (_: Exception) {
                    // A failed save leaves the editor as it is; the next edit saves again.
                }
            }
    }

    /**
     * Sends the current text. The editor clears at once; only a definite refusal puts it back, and
     * only if nothing was typed since. An uncertain admission is settled by its local id through
     * the SDK outbox, never by sending again.
     */
    fun send(onAdmitted: () -> Unit) {
        if (editor.value.text.isBlank()) return
        pendingSave?.close()
        pendingSave = null
        saveJob?.cancel()
        val submission = editor.captureAndClear(UUID.randomUUID().toString(), nowMicros())
        reply = null
        unsettled++
        scope.work.launch {
            try {
                settle(submission, editor.admit(submission), onAdmitted)
            } catch (cancellation: CancellationException) {
                // The SDK may still admit it; keep the ticket and settle it by its local id.
                runCatching { settle(submission, editor.reconcile(submission), onAdmitted) }
                throw cancellation
            } catch (failure: Exception) {
                problem = ui(R.string.could_not_queue_message)
            } finally {
                unsettled--
            }
        }
    }

    private suspend fun settle(
        submission: ComposerSubmission<ComposerDraft>,
        admission: ComposerAdmission,
        onAdmitted: () -> Unit,
    ) {
        when (admission) {
            is ComposerAdmission.Admitted -> onAdmitted()
            is ComposerAdmission.Refused -> {
                problem = ui(R.string.could_not_queue_message)
                if (!admission.restored) submission.close()
            }
            is ComposerAdmission.Reconcile ->
                settle(submission, editor.reconcile(submission), onAdmitted)
            is ComposerAdmission.NotAdmitted -> {
                problem = ui(R.string.could_not_queue_message)
                if (!admission.restored) submission.close()
            }
        }
    }

    private fun message(draft: ComposerDraft): FfiOutgoingMessage {
        val bindings = draft.mentions.filter { it.valid(draft.text) }.map { it.binding(draft.text) }
        val content = runCatching {
            encodeComposerMentions(draft.text, bindings)
        }
            .getOrDefault(draft.text)
        val emoji = runCatching {
            parseMessageContent(content).emojiUsed()
        }
            .getOrDefault(emptyList())
        return FfiOutgoingMessage(
            content,
            reply?.let { FfiMessageTarget.Remote(it) },
            emptyList(),
            emptyList(),
            null,
            emoji,
        )
    }

    override fun close() {
        // A pending autosave and unsettled sends still run in the account's work scope; the
        // generated composer is left to its cleaner so they can finish with it.
        closed = true
    }
}

@Composable
internal fun rememberConversationComposer(scope: AccountScope, channelId: String) =
    remember(scope, channelId) { ConversationComposer(scope, channelId) }
        .also { composer ->
            DisposableEffect(composer) { onDispose { composer.close() } }
        }
