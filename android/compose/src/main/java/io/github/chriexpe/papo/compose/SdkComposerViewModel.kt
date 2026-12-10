package io.github.chriexpe.papo.compose

import android.content.ContentResolver
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.ComposerAdmission
import com.papo.sdk.ComposerEditor
import com.papo.sdk.ComposerSubmission
import com.papo.sdk.generated.*
import com.papo.sdk.releaseAttachmentSources
import com.papo.sdk.stageContent
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch

/**
 * Retains the native editor across Activity recreation. ComposerEditor and its original FfiComposer
 * own capture, draft sequencing and admission; this screen owns only UI values, jobs and source
 * pins. Use one ViewModelStoreOwner per exact session incarnation, then key this model by channel
 * UUID.
 */
internal class SdkComposerViewModel(
    val owner: SdkSessionOwner,
    val channelId: String,
    private val resolver: ContentResolver,
) : ViewModel(owner.childScope()) {
    val session = owner.session
    // Activity-result routing only: a restored picker result cannot target a replacement session.
    val pickerOwnerKey = UUID.randomUUID().toString()
    private val composer = session.composer(channelId)
    private val initial = SdkComposerDraft()
    val editor =
        ComposerEditor(
            composer = composer,
            initial = initial,
            empty = { SdkComposerDraft() },
            draft = { it.body() },
            message = { it.outgoing(normalize = true) },
            restore = { original, payload -> original.restored(payload) },
        )
    var ready by mutableStateOf(false)
        private set

    var busy by mutableStateOf(false)
        private set

    var adding by mutableStateOf(0)
        private set

    var error by mutableStateOf<Int?>(null)
        private set

    var submission by mutableStateOf<ComposerSubmission<SdkComposerDraft>?>(null)
        private set

    var admission by mutableStateOf<ComposerAdmission?>(null)
        private set

    private var saveJob: Job? = null
    // Native unsaved body edits only; SDK still owns durable revisions and atomic send clearing.
    private var draftDirty = false
    private val retirement = owner.beforeClose { flushForRetirement() }

    init {
        load()
    }

    fun load() {
        if (ready || busy || owner.isRetiring || !viewModelScope.isActive) return
        busy = true
        error = null
        viewModelScope.launch {
            try {
                val stored = editor.load()
                if (stored != null) {
                    try {
                        val restored = session.nativeDraft(stored.body.message)
                        editor.edit(restored)
                    } catch (failure: Throwable) {
                        stored.body.message.releaseAttachmentSources()
                        throw failure
                    }
                }
                ready = true
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = R.string.sdk_composer_load_failed
            } finally {
                busy = false
            }
        }
    }

    fun edit(next: SdkComposerDraft) {
        if (!ready || owner.isRetiring || !viewModelScope.isActive) return
        val before = editor.value
        editor.edit(next)
        if (
            before.copy(text = next.text) != next ||
                before.text.text != next.text.text ||
                before.text.mentions != next.text.mentions
        ) {
            draftDirty = true
            saveDraft()
        }
        releaseComposerAttachments(
            before.attachments
                .map { it.input }
                .filter { old ->
                    next.attachments.none { sameComposerSource(it.input.payload, old.payload) }
                }
        )
    }

    /** Capture is synchronous; cancelling a debounce never changes the SDK's revision ordering. */
    fun saveDraft(immediate: Boolean = false) {
        saveJob?.cancel()
        if (
            !ready ||
                owner.isRetiring ||
                !draftDirty ||
                !viewModelScope.isActive ||
                editor.value.copying ||
                editor.value.attachments.any { it.problem != null } ||
                !editor.value.text.text.validUnicode()
        )
            return
        val value = editor.value
        val saved =
            try {
                editor.captureSave()
            } catch (_: Exception) {
                error = R.string.sdk_composer_save_failed
                return
            }
        saveJob =
            viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
                try {
                    if (!immediate) delay(250)
                    editor.save(saved, nowMicros())
                    if (editor.value === value) draftDirty = false
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    error = R.string.sdk_composer_save_failed
                } finally {
                    saved.close()
                }
            }
    }

    fun send(catalog: FfiEmojiCatalog? = null) {
        if (
            !ready ||
                owner.isRetiring ||
                !viewModelScope.isActive ||
                busy ||
                adding > 0 ||
                submission != null ||
                !editor.value.hasContent ||
                editor.value.attachments.any { it.problem != null }
        )
            return
        val captured =
            try {
                val wire = editor.value.outgoing(normalize = true).content
                val used =
                    (catalog?.parse(wire) ?: parseMessageContent(wire)).use { it.emojiUsed() }
                editor.edit(editor.value.copy(emoji = used))
                editor.captureAndClear(UUID.randomUUID().toString(), nowMicros())
            } catch (_: Exception) {
                error = R.string.sdk_composer_send_refused
                return
            }
        saveJob?.cancel()
        draftDirty = false
        submission = captured
        admission = null
        error = null
        busy = true
        captured.original.releaseSources() // The SDK capture already retained every original pin.
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            try {
                accept(editor.admit(captured))
            } catch (cancelled: CancellationException) {
                // A cancelled waiter proves nothing. The same ticket remains until reconciliation.
                throw cancelled
            } catch (_: Exception) {
                error = R.string.sdk_composer_reconcile_needed
            } finally {
                busy = false
            }
        }
    }

    fun reconcile() {
        val captured = submission ?: return
        if (busy || canRestoreSubmission || owner.isRetiring || !viewModelScope.isActive) return
        busy = true
        error = null
        viewModelScope.launch {
            try {
                accept(editor.reconcile(captured))
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = R.string.sdk_composer_reconcile_needed
            } finally {
                busy = false
            }
        }
    }

    private fun accept(result: ComposerAdmission) {
        admission = result
        when (result) {
            is ComposerAdmission.Admitted -> {
                submission = null
                error = null
            }
            is ComposerAdmission.Reconcile -> error = R.string.sdk_composer_reconcile_needed
            is ComposerAdmission.Refused -> {
                error = R.string.sdk_composer_send_refused
                if (result.restored) {
                    submission = null
                    draftDirty = true
                    saveDraft(immediate = true)
                }
            }
            is ComposerAdmission.NotAdmitted -> {
                error = R.string.sdk_composer_send_refused
                if (result.restored) {
                    submission = null
                    draftDirty = true
                    saveDraft(immediate = true)
                }
            }
        }
    }

    val canRestoreSubmission: Boolean
        get() =
            when (val result = admission) {
                is ComposerAdmission.Refused -> !result.restored
                is ComposerAdmission.NotAdmitted -> !result.restored
                else -> false
            }

    /**
     * Called only after an explicit user choice; automatic refusal never overwrites newer typing.
     */
    fun restoreSubmission() {
        val captured = submission ?: return
        if (!canRestoreSubmission || busy || owner.isRetiring) return
        try {
            val payload = captured.snapshot()
            val restored =
                try {
                    captured.original.restored(payload)
                } catch (failure: Throwable) {
                    payload.releaseAttachmentSources()
                    throw failure
                }
            edit(restored)
            captured.close()
            submission = null
            admission = null
            error = null
        } catch (_: Exception) {
            error = R.string.sdk_composer_restore_failed
        }
    }

    fun discardSubmission() {
        if (!canRestoreSubmission || busy || owner.isRetiring) return
        submission?.close()
        submission = null
        admission = null
        error = null
    }

    fun addAttachment(uri: Uri, filename: String? = null, onConsumed: () -> Unit = {}) {
        if (!ready || owner.isRetiring || !viewModelScope.isActive) {
            onConsumed()
            return
        }
        adding++
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            var pending: FfiPendingAttachment? = null
            var unadopted: FfiStagedAttachment? = null
            try {
                val name = filename ?: attachmentDisplayName(resolver, uri)
                pending = session.stageContent(resolver, uri)
                val staged = pending.wait()
                unadopted = staged
                val input =
                    FfiOutgoingAttachment(
                        name,
                        FfiAttachmentPayload.Staged(staged),
                        defaultAttachmentEdit(),
                        false,
                    )
                adoptAttachment(input)
                unadopted = null
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = R.string.sdk_attachment_copy_failed
            } finally {
                try {
                    unadopted?.release()
                } finally {
                    unadopted?.close()
                }
                try {
                    pending?.release()
                } finally {
                    pending?.close()
                }
                adding--
                onConsumed()
            }
        }
    }

    fun adoptAttachment(input: FfiOutgoingAttachment) {
        if (owner.isRetiring || !viewModelScope.isActive) releaseComposerAttachments(listOf(input))
        else adoptRecording(input)
    }

    /**
     * Retirement joins this admitted recorder before clearing the editor, even if its parent scope
     * was already cancelled. New UI attachments still require the active-scope fence above.
     */
    fun adoptRecording(input: FfiOutgoingAttachment): Boolean {
        if (!ready || session.isClosed()) {
            releaseComposerAttachments(listOf(input))
            return false
        }
        editor.edit(
            editor.value.copy(attachments = editor.value.attachments + ComposerAttachment(input))
        )
        draftDirty = true
        saveDraft()
        return true
    }

    fun report(message: Int) {
        error = message
    }

    /**
     * Drain the original recorder's completion before capturing the final SDK draft. Retirement
     * already blocks new UI work; its admitted recording may still add an attachment during join.
     */
    private suspend fun flushForRetirement() {
        val work = viewModelScope.coroutineContext[Job]?.children?.toList().orEmpty()
        work.forEach { it.cancel() }
        work.joinAll()
        saveJob = null
        if (
            !ready ||
                !draftDirty ||
                editor.value.copying ||
                editor.value.attachments.any { it.problem != null } ||
                !editor.value.text.text.validUnicode()
        )
            return
        try {
            editor.captureSave().use { editor.save(it, nowMicros()) }
            draftDirty = false
        } catch (_: Exception) {
            error = R.string.sdk_composer_save_failed
        }
    }

    override fun onCleared() {
        retirement.close()
        val held = editor.value
        val captured = submission
        // ViewModel cancels its scope before this callback. Release after its provider/admission
        // waiters have unwound, never close a generated wrapper underneath an active foreign call.
        requireNotNull(viewModelScope.coroutineContext[Job]).invokeOnCompletion {
            held.releaseSources()
            captured?.close()
            composer.close()
        }
    }
}

internal fun nowMicros(): Long = System.currentTimeMillis() * 1_000
