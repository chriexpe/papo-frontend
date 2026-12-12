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
import com.papo.sdk.ComposerSave
import com.papo.sdk.ComposerSubmission
import com.papo.sdk.generated.FfiAttachmentPayload
import com.papo.sdk.generated.FfiDraftBody
import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOperationKind
import com.papo.sdk.generated.FfiOutgoingMessage
import com.papo.sdk.generated.FfiStagedAttachment
import com.papo.sdk.generated.encodeComposerMentions
import com.papo.sdk.generated.gifMessage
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

    /** The files to send with the text, in order; part of the draft. */
    var tiles by mutableStateOf<List<ComposerTile>>(emptyList())
        private set

    /** The custom embeds to send with the text, in order; part of the draft. */
    var embeds by mutableStateOf<List<FfiEmbedInput>>(emptyList())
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
                tiles = restoredTiles(payload)
                embeds = payload.embeds
                original
            },
        )

    val draft: ComposerDraft
        get() = editor.value

    // Copies still running, by tile: removing a tile cancels its copy.
    private val copies = mutableMapOf<String, Job>()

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

    /** Replaces the embeds, as the embed editor's Apply hands them over. */
    fun replaceEmbeds(next: List<FfiEmbedInput>) {
        embeds = next
        editor.edit(editor.value)
        scheduleSave()
    }

    fun replyTo(messageId: String?) {
        reply = messageId
        editor.edit(editor.value)
        scheduleSave()
    }

    /**
     * Adds picked files to the tray. Each is copied into the SDK's staging as it arrives; the tile
     * shows at once, and a file that cannot be read leaves the tray with a note.
     */
    fun attach(
        context: Context,
        uris: List<Uri>,
        name: String? = null,
        afterCopy: () -> Unit = {},
    ) {
        uris.forEach { uri ->
            val picked =
                context.describe(uri).let { if (name != null) it.copy(name = name) else it }
            val input =
                runCatching { scope.session.beginAttachmentInput() }.getOrNull() ?: return@forEach
            val key = UUID.randomUUID().toString()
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
            scheduleSave()
            copies[key] =
                scope.work.launch {
                    try {
                        input.copyFrom(context, uri)
                        input.finish()
                        tiles = tiles.map { tile ->
                            if (tile.key == key) tile.copy(copying = false) else tile
                        }
                        // Staging succeeded; an inspection that cannot run leaves the file unread.
                        val reading = runCatching {
                            scope.inspect(input.pending().wait())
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
                        if (tiles.any { it.key == key }) {
                            tiles = tiles.filterNot { it.key == key }
                            problem = ui(R.string.couldn_t_attach_this_file)
                        }
                    } finally {
                        copies.remove(key)
                        afterCopy()
                    }
                    scheduleSave()
                }
        }
    }

    /**
     * Sends a picked GIF at once as its own message, as a reply when one is open; the text being
     * written stays. A provider's GIF goes as its link, which the server makes a GIF embed; one of
     * this account's own GIFs goes as the attachment the SDK makes of its copy. The SDK queues it.
     */
    fun sendGif(choice: PickedGif, onQueued: () -> Unit) {
        val replying = reply
        replyTo(null)
        scope.work.launch {
            try {
                val message =
                    when (choice) {
                        is PickedGif.Provider -> gifMessage(choice.gif)
                        is PickedGif.Owned ->
                            FfiOutgoingMessage(
                                "",
                                null,
                                emptyList(),
                                listOf(scope.session.selectOwnedGif(choice.gif.id)),
                                null,
                                emptyList(),
                            )
                    }
                scope.session
                    .outgoing()
                    .enqueue(
                        channelId,
                        UUID.randomUUID().toString(),
                        FfiOperationKind.Message(
                            message.copy(replyTo = replying?.let { FfiMessageTarget.Remote(it) })
                        ),
                        nowMicros(),
                    )
                onQueued()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                problem = ui(R.string.couldn_t_attach_this_gif)
                // The reply stays open for another try, unless another was chosen meanwhile.
                if (reply == null) replyTo(replying)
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
        scheduleSave()
    }

    fun remove(key: String) {
        tiles = tiles.filterNot { it.key == key }
        copies.remove(key)?.cancel()
        scheduleSave()
    }

    /** Replaces one tile's choices (spoiler, name, cleaning); the bytes stay as staged. */
    fun change(key: String, change: (ComposerTile) -> ComposerTile) {
        tiles = tiles.map { if (it.key == key) change(it) else it }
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
        if (!canSend) return
        pendingSave?.close()
        pendingSave = null
        saveJob?.cancel()
        val submission = editor.captureAndClear(UUID.randomUUID().toString(), nowMicros())
        reply = null
        tiles = emptyList()
        embeds = emptyList()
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
    }
}

@Composable
internal fun rememberConversationComposer(scope: AccountScope, channelId: String) =
    remember(scope, channelId) { ConversationComposer(scope, channelId) }
        .also { composer ->
            DisposableEffect(composer) { onDispose { composer.close() } }
        }
