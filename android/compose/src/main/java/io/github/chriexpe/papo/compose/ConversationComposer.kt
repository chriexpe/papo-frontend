package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import com.papo.sdk.ComposerAdmission
import com.papo.sdk.ComposerEditor
import com.papo.sdk.ComposerSubmission
import com.papo.sdk.generated.FfiAttachmentPayload
import com.papo.sdk.generated.FfiDraftBody
import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOutgoingMessage
import com.papo.sdk.generated.FfiStagedAttachment
import com.papo.sdk.generated.encodeComposerMentions
import com.papo.sdk.generated.parseMessageContent
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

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

    /**
     * True while a full-screen composer dialog (the embed editor, a file's options) covers the
     * timeline: what arrives under it has not been seen, so it must not be reported read.
     */
    var covering by mutableStateOf(false)

    /** The files to send with the text, in order; part of the draft. */
    var tiles by mutableStateOf<List<ComposerTile>>(emptyList())
        private set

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
    private val copies = mutableMapOf<String, Job>()

    // Capture files the tray's tiles preview, by tile; each goes when its tile leaves the tray.
    private val ownedFiles = mutableMapOf<String, java.io.File>()

    private fun sweepOwnedFiles() {
        ownedFiles.keys
            .filter { key -> tiles.none { it.key == key } }
            .forEach { ownedFiles.remove(it)?.delete() }
    }

    private val autosave = ComposerAutosave(scope, editor)
    private var closed = false

    init {
        scope.work.launch {
            // A composer left a moment ago may still be saving its last edit: wait for it, so this
            // writer reads what it wrote and the two never order each other's saves.
            scope.composerWork[channelId]?.join()
            val saved = runCatching { editor.load() }.getOrNull() ?: return@launch
            // Typing that started before the draft arrived wins over the saved one.
            if (closed || editor.value.text.isNotEmpty()) return@launch
            val body = saved.body.message
            val decoded =
                runCatching { scope.session.decodeComposerMentions(body.content) }.getOrNull()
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
        if (typed) runCatching { scope.session.reportTyping(channelId) }
    }

    /**
     * The outgoing body changed outside the text field (a file, a card, the reply): the editor
     * moves on, because the SDK ignores a save whose sequence it has already stored, then saves.
     */
    private fun bodyChanged() {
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

    /**
     * Adds picked files to the tray. Each is copied into the SDK's staging as it arrives; the tile
     * shows at once, and a file that cannot be read leaves the tray with a note.
     */
    fun attach(
        context: Context,
        uris: List<Uri>,
        name: String? = null,
        ownedFile: java.io.File? = null,
    ) {
        uris.forEach { uri ->
            val picked =
                context.describe(uri).let { if (name != null) it.copy(name = name) else it }
            val input =
                runCatching { scope.session.beginAttachmentInput() }.getOrNull() ?: return@forEach
            val key = UUID.randomUUID().toString()
            // The capture is also the tile's preview (and the image editor's source), so it stays
            // until the tile leaves the tray.
            ownedFile?.let { ownedFiles[key] = it }
            tiles =
                tiles +
                    ComposerTile(
                        key,
                        picked.name,
                        picked.mime,
                        picked.sizeBytes,
                        uri,
                        FfiAttachmentPayload.Pending(input.pending()),
                        copying = true,
                    )
            bodyChanged()
            copies[key] =
                scope.work.launch {
                    // Whether the file was still in the tray when its copy ended: one already
                    // sent or removed leaves the draft as it is.
                    var inTray = false
                    try {
                        input.copyFrom(context, uri)
                        input.finish()
                        inTray = tiles.any { it.key == key }
                        // From here the tile holds the staged file itself, which is what a draft
                        // saves and a send takes; the unfinished copy's handle is done with.
                        val staged = input.pending().wait()
                        tiles = tiles.map { tile ->
                            if (tile.key == key)
                                tile.copy(
                                    copying = false,
                                    payload = FfiAttachmentPayload.Staged(staged),
                                )
                            else tile
                        }
                        // Staging succeeded; an inspection that cannot run leaves the file unread.
                        val reading = runCatching {
                            scope.inspect(staged)
                        }
                            .getOrDefault(TileReading(TileInspection.Unknown))
                        tiles = tiles.map { tile ->
                            if (tile.key == key)
                                tile.copy(
                                    inspection = reading.inspection,
                                    picture = reading.picture,
                                )
                            else tile
                        }
                    } catch (cancellation: CancellationException) {
                        input.cancel()
                        throw cancellation
                    } catch (_: Exception) {
                        input.cancel()
                        // A tile removed while it copied is no failure.
                        inTray = tiles.any { it.key == key }
                        if (inTray) {
                            tiles = tiles.filterNot { it.key == key }
                            problem = ui(R.string.couldn_t_attach_this_file)
                            sweepOwnedFiles()
                        }
                    } finally {
                        copies.remove(key)
                        if (closed) ownedFiles.remove(key)?.delete()
                    }
                    if (inTray) bodyChanged()
                }
        }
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
                if (!admission.restored) keepRefused(submission)
            }
            is ComposerAdmission.Reconcile ->
                settle(submission, editor.reconcile(submission), onAdmitted)
            is ComposerAdmission.NotAdmitted -> {
                problem = ui(R.string.could_not_queue_message)
                if (!admission.restored) keepRefused(submission)
            }
        }
    }

    private fun keepRefused(submission: ComposerSubmission<ComposerDraft>) {
        refused.keep(submission)
    }

    /** Drops the refused messages the person does not want back. */
    fun discardRefused() = refused.discard()

    /**
     * Puts the refused messages (text, mentions, files, cards, a reply when none is open) back in
     * front of what is being typed, which stays as it is after them.
     */
    fun restoreRefused() {
        val back = refused.takeBack(editor.value, tiles, embeds, reply, ::restoredTiles) ?: return
        tiles = back.tiles
        embeds = back.embeds
        reply = back.reply
        editor.edit(back.draft)
        problem = ""
        bodyChanged()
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

    override fun close() {
        // A pending autosave and unsettled sends still run in the account's work scope; the
        // generated composer is left to its cleaner so they can finish with it. A recording
        // stops and lands in this conversation's draft, as on desktop when the view leaves it.
        recorder.stop()
        closed = true
        // The tray is gone with the screen, and so are the captures its tiles previewed.
        // A capture still being copied goes when its copy ends.
        ownedFiles.keys.filter { it !in copies }.forEach { ownedFiles.remove(it)?.delete() }
        // A refused message not taken back before leaving goes into the draft, not nowhere.
        restoreRefused()
        // Save what is pending now rather than after the debounce, and let the next composer of
        // this conversation wait for it.
        autosave.flush()?.let { flushing ->
            scope.composerWork[channelId] = flushing
            flushing.invokeOnCompletion { scope.composerWork.remove(channelId, flushing) }
        }
    }
}

@Composable
internal fun rememberConversationComposer(scope: AccountScope, channelId: String) =
    remember(scope, channelId) { ConversationComposer(scope, channelId) }
        .also { composer ->
            DisposableEffect(composer) { onDispose { composer.close() } }
        }
