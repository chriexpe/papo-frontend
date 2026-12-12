package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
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
 * One conversation's composer: the native editor value (text, selection, IME, mention bindings) and
 * its reply target, over the SDK's durable draft and atomic draft-to-outbox admission. The SDK owns
 * the saved draft, the send queue, retries and every uncertain outcome; this holds only what the
 * editor shows and the tickets of sends that have not been settled yet.
 */
@Stable
internal class ConversationComposer(
    val session: FfiSession,
    val channelId: String,
    /** Outlives every screen: late copies, settlements and recordings finish in it. */
    val work: CoroutineScope,
    private val onRetired: (ConversationComposer) -> Unit,
) {
    private val native = session.composer(channelId)

    /** How many screens show this composer now; it is kept while work of its own is running. */
    private var attached = 0

    /** The message being replied to, by its backend id; part of the draft. */
    var reply by mutableStateOf<String?>(null)
        private set

    /** Shown under the composer when a send was refused or could not be confirmed. */
    var problem by mutableStateOf("")
        internal set

    /**
     * True while a full-screen composer dialog (the embed editor, a file's options) covers the
     * timeline: what arrives under it has not been seen, so it must not be reported read.
     */
    var covering by mutableStateOf(false)

    /** The files to send with the text, in order; part of the draft. */
    var tiles by mutableStateOf<List<ComposerTile>>(emptyList())
        internal set

    /** The custom embeds to send with the text, in order; part of the draft. */
    var embeds by mutableStateOf<List<FfiEmbedInput>>(emptyList())
        private set

    /** Messages the SDK definitely refused that newer typing kept the editor from taking back. */
    private val refused = RefusedSends()
    val refusedCount: Int
        get() = refused.count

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
                tiles = restoredTiles(payload)
                embeds = payload.embeds
                original
            },
        )

    val draft: ComposerDraft
        get() = editor.value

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

    private val autosave = ComposerAutosave(work, editor, ::retireIfIdle)
    private var closed = false

    init {
        work.launch {
            val saved = runCatching { editor.load() }.getOrNull() ?: return@launch
            // Typing that started before the draft arrived wins over the saved one.
            if (closed || editor.value.text.isNotEmpty()) return@launch
            val body = saved.body.message
            val decoded =
                runCatching { session.decodeComposerMentions(body.content) }.getOrNull()
                    ?: return@launch
            editor.edit(ComposerDraft.fromDecoded(decoded))
            reply = (body.replyTo as? FfiMessageTarget.Remote)?.id
            if (tiles.isEmpty()) tiles = restoredTiles(body)
            if (embeds.isEmpty()) embeds = body.embeds
        }
    }

    /** Every edit: shown at once, captured for saving before the debounce, typing reported. */
    fun update(next: ComposerDraft) {
        val typed = next.text != editor.value.text && next.text.isNotBlank()
        editor.edit(next)
        problem = ""
        scheduleSave()
        if (typed) runCatching { session.reportTyping(channelId) }
    }

    /**
     * The outgoing body changed outside the text field (a file, a card, the reply): the editor
     * moves on, because the SDK ignores a save whose sequence it has already stored, then saves.
     */
    internal fun bodyChanged() {
        editor.edit(editor.value)
        scheduleSave()
    }

    /** Replaces the embeds, as the embed editor's Apply hands them over. */
    fun replaceEmbeds(next: List<FfiEmbedInput>) {
        embeds = next
        bodyChanged()
    }

    fun replyTo(messageId: String?) {
        reply = messageId
        bodyChanged()
    }

    /** Shows [text] under the composer until the next edit. */
    fun note(text: String) {
        problem = text
    }

    /** This conversation's voice recording, while one runs. */
    val recorder = VoiceRecorder(this)

    /** Puts a finished recording in the tray, staged as the SDK made it. */
    fun addRecording(staged: FfiStagedAttachment, name: String) {
        tiles =
            tiles +
                ComposerTile(
                    UUID.randomUUID().toString(),
                    name,
                    mimeOf(name),
                    staged.sizeBytes().toLong(),
                    null,
                    FfiAttachmentPayload.Staged(staged),
                )
        bodyChanged()
    }

    fun remove(key: String) {
        tiles = tiles.filterNot { it.key == key }
        copies.remove(key)?.cancel()
        sweepOwnedFiles()
        bodyChanged()
    }

    /** Replaces one tile's choices (spoiler, name, cleaning); the bytes stay as staged. */
    fun change(key: String, change: (ComposerTile) -> ComposerTile) {
        tiles = tiles.map { if (it.key == key) change(it) else it }
        bodyChanged()
    }

    private fun scheduleSave() = autosave.schedule()

    /**
     * Sends the current text. The editor clears at once; only a definite refusal puts it back, and
     * only if nothing was typed since. An uncertain admission is settled by its local id through
     * the SDK outbox, never by sending again.
     */
    fun send(onAdmitted: () -> Unit) {
        if (!canSend) return
        autosave.cancel()
        val submission = editor.captureAndClear(UUID.randomUUID().toString(), nowMicros())
        reply = null
        tiles = emptyList()
        embeds = emptyList()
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
                retireIfIdle()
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
                if (admission.restored) autosave.schedule() else keepRefused(submission)
            }
            is ComposerAdmission.Reconcile ->
                settle(submission, editor.reconcile(submission), onAdmitted)
            is ComposerAdmission.NotAdmitted -> {
                problem = ui(R.string.could_not_queue_message)
                if (admission.restored) autosave.schedule() else keepRefused(submission)
            }
        }
    }

    private fun keepRefused(submission: ComposerSubmission<ComposerDraft>) {
        refused.keep(submission)
    }

    /** Drops the refused messages the person does not want back. */
    fun discardRefused() {
        refused.discard()
        retireIfIdle()
    }

    /**
     * Puts the refused messages (text, mentions, files, cards, a reply when none is open) back in
     * front of what is being typed, which stays as it is after them. The combined draft must be one
     * the SDK accepts (its limits on text and files): the refused messages are kept as they are
     * until it has been saved, and put back as they were when it is refused.
     */
    fun restoreRefused() {
        val back =
            refused.prepareRestore(editor.value, tiles, embeds, reply, ::restoredTiles) ?: return
        val before = Triple(editor.value, tiles, Pair(embeds, reply))
        tiles = back.tiles
        embeds = back.embeds
        reply = back.reply
        editor.edit(back.draft)
        problem = ""
        work.launch {
            if (autosave.saveChecked()) refused.commit(back)
            else {
                // Too much together. Nothing typed since is touched; the messages stay held.
                if (editor.value === back.draft) {
                    tiles = before.second
                    embeds = before.third.first
                    reply = before.third.second
                    editor.edit(before.first)
                }
                refused.abandon(back)
                problem = ui(R.string.could_not_restore_message)
            }
            retireIfIdle()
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
            embeds,
            tiles.map(ComposerTile::outgoing),
            null,
            emoji,
        )
    }

    /** Text, a file or an embed. */
    val canSend: Boolean
        get() = editor.value.text.isNotBlank() || tiles.isNotEmpty() || embeds.isNotEmpty()

    /** A saved or refused draft's files, back in the tray without their thumbnails. */
    private fun restoredTiles(message: FfiOutgoingMessage): List<ComposerTile> =
        message.attachments.map {
            ComposerTile(
                UUID.randomUUID().toString(),
                it.filename,
                mimeOf(it.filename),
                -1,
                null,
                it.payload,
                it.edit,
                it.spoiler,
            )
        }

    /** A screen starts showing this composer. */
    internal fun attach() {
        attached += 1
    }

    /**
     * A screen stopped showing it. What is pending saves now and a recording stops and is kept; the
     * composer itself stays while a copy, a send, a refused message or a recording of its is still
     * running, so each lands in this conversation however the screen came and went.
     */
    internal fun detach() {
        attached -= 1
        if (attached > 0) return
        recorder.stop()
        autosave.flush()
        retireIfIdle()
    }

    /** Ends this composer once nothing of its is running and no screen shows it. */
    internal fun retireIfIdle() {
        val idle =
            !closed &&
                attached == 0 &&
                copies.isEmpty() &&
                unsettled == 0 &&
                refused.count == 0 &&
                recorder.shown == null &&
                !autosave.busy
        if (!idle) return
        closed = true
        // Its tray lives on in the saved draft, without the captures its previews read.
        ownedFiles.values.forEach { it.delete() }
        ownedFiles.clear()
        onRetired(this)
    }
}
