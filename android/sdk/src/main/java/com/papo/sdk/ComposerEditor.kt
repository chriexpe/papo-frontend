package com.papo.sdk

import androidx.annotation.MainThread
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.papo.sdk.generated.FfiAdmissionFailure
import com.papo.sdk.generated.FfiAdmissionOutcome
import com.papo.sdk.generated.FfiComposer
import com.papo.sdk.generated.FfiComposerException
import com.papo.sdk.generated.FfiComposerSave
import com.papo.sdk.generated.FfiComposerSubmission
import com.papo.sdk.generated.FfiDraft
import com.papo.sdk.generated.FfiDraftBody
import com.papo.sdk.generated.FfiOutgoingException
import com.papo.sdk.generated.FfiOutgoingMessage
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

/** A captured native edit. Its sequence belongs only to the editor that produced it. */
class ComposerSave
internal constructor(
    internal val owner: Any,
    internal val native: FfiComposerSave,
) : AutoCloseable {
    private val released = AtomicBoolean()

    override fun close() {
        if (released.compareAndSet(false, true)) {
            try {
                native.release()
            } finally {
                native.close()
            }
        }
    }
}

/**
 * One immutable send identity captured before any suspension. Keep this ticket if admission is
 * canceled or requires reconciliation; inspect the SDK outgoing service with localId. A ticket may
 * start admission only once, so reusing it cannot silently create a second send attempt. Close it
 * explicitly after reconciliation or when discarding a rejected submission that could not replace
 * newer typing. Known admission and successful automatic restoration close it themselves.
 */
class ComposerSubmission<Editor>
internal constructor(
    internal val owner: Any,
    val localId: String,
    internal val sequence: ULong,
    val original: Editor,
    internal val native: FfiComposerSubmission,
) : AutoCloseable {
    internal var started = false
    private val released = AtomicBoolean()

    val isClosed: Boolean
        get() = released.get()

    /**
     * Fresh owned SDK attachment wrappers paired with the originally captured payload. A canceled
     * or uncertain submission must first be reconciled with localId; this is never retry
     * permission. Original preserves native text/selection/IME facts, but its old tile handles may
     * be disposed.
     */
    fun snapshot(): FfiOutgoingMessage = native.snapshot()

    override fun close() {
        if (released.compareAndSet(false, true)) {
            try {
                native.release()
            } finally {
                native.close()
            }
        }
    }
}

/**
 * The SDK's admission result, separate from later queued/preparing/failed/unknown outbox states.
 */
sealed interface ComposerAdmission {
    data class Admitted(val localId: String) : ComposerAdmission

    data class Refused(
        val localId: String,
        val reason: FfiOutgoingException,
        val restored: Boolean,
    ) : ComposerAdmission

    data class Reconcile(val localId: String, val reason: FfiOutgoingException) : ComposerAdmission

    /** Settled by [ComposerEditor.reconcile]: nothing entered the outbox under this localId. */
    data class NotAdmitted(val localId: String, val restored: Boolean) : ComposerAdmission
}

/**
 * One native editor's text/selection/IME value and immediate visible clearing. Editor must be an
 * immutable native value; generated payload lists returned by draft/message must not be mutated.
 *
 * The same SDK ComposerDraft owns durable revisions, ordered saves and atomic composer-to-outbox
 * admission. This adapter stores no durable draft revision, queue, retry state or attachment cache.
 * Retain one instance and one generated composer for the editor lifetime. UI calls and resumptions
 * run on the main dispatcher; disposal cancels its caller scope before closing the generated
 * object. Restore is an immutable-value mapper: adopt each fresh payload source or explicitly
 * release any unused source. It must not publish side effects before returning its restored native
 * value.
 */
class ComposerEditor<Editor>(
    private val composer: FfiComposer,
    initial: Editor,
    private val empty: () -> Editor,
    private val draft: (Editor) -> FfiDraftBody,
    private val message: (Editor) -> FfiOutgoingMessage,
    private val restore: (Editor, FfiOutgoingMessage) -> Editor,
) {
    private val owner = Any()
    private var sequence = 0uL

    var value: Editor by mutableStateOf(initial)
        private set

    /** Every typing, selection/IME or attachment edit advances the native editor position. */
    @MainThread
    fun edit(next: Editor) {
        advance()
        value = next
    }

    /**
     * Capture before launching/debouncing a save. Rust retains original SDK attachment pins even
     * when an old UI tile disposes its wrapper. Close a capture abandoned before save is invoked.
     */
    @MainThread
    fun captureSave(): ComposerSave =
        ComposerSave(owner, composer.captureSave(sequence, draft(value)))

    /** Superseded autosaves are successful SDK no-ops. Kotlin does not order durable commits. */
    suspend fun save(saved: ComposerSave, atUs: Long) {
        require(saved.owner === owner) { "composer capture belongs to another editor" }
        try {
            saved.native.save(atUs)
        } finally {
            saved.close()
        }
    }

    /**
     * Reads the durable draft without overwriting native text that may have changed while awaiting
     * it. The UI chooses when to initialize its editor from the returned body.
     */
    suspend fun load(): FfiDraft? = composer.load()

    /**
     * Captures the operation identity and payload and clears visibly before any foreign await.
     * localId is a newly chosen UUID retained by the caller, never regenerated during
     * reconciliation. No separate save of the empty editor is scheduled: the SDK admission owns
     * durable clearing.
     */
    @MainThread
    fun captureAndClear(localId: String, atUs: Long): ComposerSubmission<Editor> {
        val original = value
        val payload = message(original)
        val cleared = empty()
        val position = advance()
        // Capture synchronously before UI disposal can release the original generated file handles.
        val native = composer.capture(position, localId, payload, atUs)
        value = cleared
        return ComposerSubmission(owner, localId, position, original, native)
    }

    /**
     * Restores only the SDK's definite NotAdmitted result, and only if the user has not edited
     * since this clear. CancellationException propagates: cancellation means the caller stopped
     * waiting, and the SDK may still finish admission. Keep the ticket and reconcile its exact
     * localId before explicitly closing it. A rejection preserving newer typing also keeps the
     * original payload.
     */
    @MainThread
    suspend fun admit(submission: ComposerSubmission<Editor>): ComposerAdmission {
        require(submission.owner === owner) { "composer submission belongs to another editor" }
        check(!submission.started) { "composer submission already started" }
        currentCoroutineContext().ensureActive()
        submission.started = true
        return try {
            submission.native.admit()
            submission.close()
            ComposerAdmission.Admitted(submission.localId)
        } catch (failure: FfiComposerException.Rejected) {
            if (failure.disposition == FfiAdmissionFailure.NOT_ADMITTED) {
                ComposerAdmission.Refused(
                    submission.localId,
                    failure.reason,
                    restoreUnedited(submission),
                )
            } else {
                ComposerAdmission.Reconcile(submission.localId, failure.reason)
            }
        }
    }

    /**
     * Settles a Reconcile result, or an admit whose caller was cancelled, through the SDK outbox by
     * the ticket's exact localId; the SDK first waits for any attempt still running. NotAdmitted
     * restores exactly as a definite refusal does. Admitted speaks for the localId, not for this
     * ticket's payload, and closes the ticket: recovery belongs to the outbox. A failure propagates
     * and keeps the ticket open, because it proves nothing.
     */
    @MainThread
    suspend fun reconcile(submission: ComposerSubmission<Editor>): ComposerAdmission {
        require(submission.owner === owner) { "composer submission belongs to another editor" }
        check(submission.started) { "only a started composer submission can be reconciled" }
        return when (submission.native.reconcile()) {
            FfiAdmissionOutcome.ADMITTED -> {
                submission.close()
                ComposerAdmission.Admitted(submission.localId)
            }
            FfiAdmissionOutcome.NOT_ADMITTED ->
                ComposerAdmission.NotAdmitted(submission.localId, restoreUnedited(submission))
        }
    }

    /**
     * Puts the submission back if the user has not edited since its clear, closing the ticket.
     * Otherwise the ticket keeps the original payload for the caller.
     */
    private fun restoreUnedited(submission: ComposerSubmission<Editor>): Boolean {
        if (sequence != submission.sequence) {
            return false
        }
        advance()
        // The original editor retains text/selection/IME facts; the captured SDK payload supplies
        // fresh attachment wrappers for any tiles disposed on clear.
        val payload = submission.snapshot()
        value =
            try {
                restore(submission.original, payload)
            } catch (failure: Throwable) {
                try {
                    payload.releaseAttachmentSources()
                } catch (cleanup: Throwable) {
                    failure.addSuppressed(cleanup)
                }
                throw failure
            }
        submission.close()
        return true
    }

    private fun advance(): ULong {
        check(sequence < ULong.MAX_VALUE) { "composer editor sequence exhausted" }
        sequence += 1uL
        return sequence
    }
}
