package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.papo.sdk.ComposerAdmission
import com.papo.sdk.ComposerEditor
import com.papo.sdk.ComposerSubmission
import com.papo.sdk.generated.FfiAttachmentPayload
import com.papo.sdk.generated.FfiDraftBody
import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOutgoingMessage
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiStagedAttachment
import com.papo.sdk.generated.encodeComposerMentions
import com.papo.sdk.generated.parseMessageContent
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * One conversation's composer: the native editor value (text, selection, IME, mention bindings,
 * reply, files, embeds) over the SDK's durable draft and atomic draft-to-outbox admission. The SDK
 * owns the saved draft, the send queue, retries and every uncertain outcome; this holds only what
 * the editor shows and the tickets of sends that have not been settled yet.
 *
 * One exists per account session and conversation for as long as the session (see
 * [ConversationComposers]), so it is the draft's only writer, and a copy, settlement or recording
 * that ends after its screen has gone still lands in it.
 */
@Stable
internal class ConversationComposer(
    val session: FfiSession,
    val channelId: String,
    /** Lives as long as the session: late copies, settlements and recordings finish in it. */
    internal val work: CoroutineScope,
) {
    /** How many screens show this composer now. */
    private var shown = 0

    /** Shown under the composer when a send was refused or could not be confirmed. */
    var problem by mutableStateOf("")
        private set

    /** Messages the SDK definitely refused that newer typing kept the editor from taking back. */
    private val refused = RefusedSends()
    val refusedCount: Int
        get() = refused.count

    /** A restore of the refused messages is being saved. */
    private var restoring = false

    /** Sends whose admission is not settled yet: their tickets keep the original payload. */
    var unsettled by mutableIntStateOf(0)
        private set

    val editor =
        ComposerEditor(
            session.composer(channelId),
            ComposerBody(),
            empty = { ComposerBody() },
            draft = { FfiDraftBody(message(it), it.draft.mentions.map(ComposerMention::userId)) },
            message = ::message,
            restore = { original, payload -> original.withPayloadOf(payload) },
        )

    private val body: ComposerBody
        get() = editor.value

    val draft: ComposerDraft
        get() = body.draft

    /** The message being replied to, by its backend id. */
    val reply: String?
        get() = body.reply

    /** The files to send with the text, in order. */
    val tiles: List<ComposerTile>
        get() = body.tiles

    /** The custom embeds to send with the text, in order. */
    val embeds: List<FfiEmbedInput>
        get() = body.embeds

    // Copies still running, by tile: removing a tile cancels its copy.
    internal val copies = mutableMapOf<String, Job>()

    // Capture files the tray's tiles preview, by tile; each goes when its tile leaves the tray.
    internal val ownedFiles = mutableMapOf<String, java.io.File>()

    internal fun sweepOwnedFiles() {
        // A capture is read until its tile has left the tray and its copy has finished with it.
        ownedFiles.keys
            .filter { key -> tiles.none { it.key == key } && key !in copies }
            .forEach { ownedFiles.remove(it)?.delete() }
    }

    private val autosave = ComposerAutosave(work, editor)

    /** This conversation's voice recording, while one runs. */
    val recorder = VoiceRecorder(this)

    init {
        work.launch {
            val saved = runCatching { editor.load() }.getOrNull() ?: return@launch
            // Anything done before the draft arrived wins over the saved one.
            if (!body.isEmpty) return@launch
            val message = saved.body.message
            val decoded =
                runCatching { session.decodeComposerMentions(message.content) }.getOrNull()
                    ?: return@launch
            editor.edit(ComposerBody(ComposerDraft.fromDecoded(decoded)).withPayloadOf(message))
        }
    }

    /** Moves the editor to [next], which the SDK saves once typing settles. */
    private fun edit(next: ComposerBody) {
        editor.edit(next)
        autosave.schedule()
    }

    /** Every text edit: shown at once, captured for saving before the debounce, typing reported. */
    fun update(next: ComposerDraft) {
        val typed = next.text != draft.text && next.text.isNotBlank()
        edit(body.copy(draft = next))
        problem = ""
        if (typed) runCatching { session.reportTyping(channelId) }
    }

    /** Replaces the embeds, as the embed editor's Apply hands them over. */
    fun replaceEmbeds(next: List<FfiEmbedInput>) = edit(body.copy(embeds = next))

    fun replyTo(messageId: String?) = edit(body.copy(reply = messageId))

    /** Shows [text] under the composer until the next edit. */
    fun note(text: String) {
        problem = text
    }

    /** Puts [tile] at the end of the tray. */
    internal fun add(tile: ComposerTile) = edit(body.copy(tiles = tiles + tile))

    /** Puts a finished recording in the tray, staged as the SDK made it. */
    fun addRecording(staged: FfiStagedAttachment, name: String) =
        add(
            ComposerTile(
                UUID.randomUUID().toString(),
                name,
                mimeOf(name),
                staged.sizeBytes().toLong(),
                null,
                FfiAttachmentPayload.Staged(staged),
            )
        )

    fun remove(key: String) {
        copies.remove(key)?.cancel()
        edit(body.copy(tiles = tiles.filterNot { it.key == key }))
        sweepOwnedFiles()
    }

    /**
     * Replaces one tile (its choices, or what its copy found); the bytes stay as staged. A tile no
     * longer in the tray (sent or removed) leaves the draft as it is.
     */
    fun change(key: String, change: (ComposerTile) -> ComposerTile) {
        if (tiles.none { it.key == key }) return
        edit(body.copy(tiles = tiles.map { if (it.key == key) change(it) else it }))
    }

    /**
     * Sends the current message. The editor clears at once; only a definite refusal puts it back,
     * and only if nothing was changed since. An uncertain admission is settled by its local id
     * through the SDK outbox, never by sending again.
     */
    fun send(onAdmitted: () -> Unit) {
        if (!canSend) return
        autosave.cancel()
        val submission = editor.captureAndClear(UUID.randomUUID().toString(), nowMicros())
        sweepOwnedFiles()
        unsettled++
        work.launch {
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
        submission: ComposerSubmission<ComposerBody>,
        admission: ComposerAdmission,
        onAdmitted: () -> Unit,
    ) {
        when (admission) {
            is ComposerAdmission.Admitted -> onAdmitted()
            is ComposerAdmission.Refused -> refusedBack(submission, admission.restored)
            is ComposerAdmission.Reconcile ->
                settle(submission, editor.reconcile(submission), onAdmitted)
            is ComposerAdmission.NotAdmitted -> refusedBack(submission, admission.restored)
        }
    }

    /** A definite refusal: back in the editor and saved there, or held for the person. */
    private fun refusedBack(submission: ComposerSubmission<ComposerBody>, restored: Boolean) {
        problem = ui(R.string.could_not_queue_message)
        if (restored) autosave.schedule() else refused.keep(submission)
    }

    /** Drops the refused messages the person does not want back; not while a restore saves. */
    fun discardRefused() {
        if (!restoring) refused.discard()
    }

    /**
     * Puts the refused messages (text, mentions, files, cards, a reply when none is open) back in
     * front of what is being written, which stays as it is after them. The combined draft must be
     * one the SDK accepts (its limits on text and files): the refused messages stay held until it
     * is saved. Refused, it goes back as it was, unless something was changed since: then the
     * person has the messages in the editor, and a send of it is refused and held again.
     */
    fun restoreRefused() {
        if (restoring) return
        val before = body
        val back = refused.prepareRestore(before) ?: return
        restoring = true
        editor.edit(back.body)
        problem = ""
        work.launch {
            try {
                if (autosave.saveChecked() || editor.value !== back.body) refused.commit(back)
                else {
                    edit(before)
                    refused.abandon(back)
                    problem = ui(R.string.could_not_restore_message)
                }
            } finally {
                restoring = false
            }
        }
    }

    private fun message(body: ComposerBody): FfiOutgoingMessage {
        val draft = body.draft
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
            body.reply?.let { FfiMessageTarget.Remote(it) },
            body.embeds,
            body.tiles.map(ComposerTile::outgoing),
            null,
            emoji,
        )
    }

    /** Text, a file or an embed. */
    val canSend: Boolean
        get() = draft.text.isNotBlank() || tiles.isNotEmpty() || embeds.isNotEmpty()

    /** A screen starts showing this composer. */
    internal fun shown() {
        shown += 1
    }

    /**
     * A screen stopped showing it. Once none does, a recording stops and is kept, and what is
     * waiting to be saved is saved now.
     */
    internal fun hidden() {
        shown -= 1
        if (shown > 0) return
        recorder.stop()
        autosave.flush()
    }

    /** Its session closed: the refused messages and the captures its tray previewed go. */
    internal fun closed() {
        refused.discard()
        ownedFiles.values.forEach { it.delete() }
        ownedFiles.clear()
    }
}
