package io.github.chriexpe.papo.compose

import com.papo.sdk.ComposerEditor
import com.papo.sdk.ComposerSave
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How long typing settles before the draft is saved; the capture is taken at the edit itself. */
private const val AUTOSAVE_DELAY_MS = 400L

/**
 * The debounced saving of one conversation's draft through its [editor]. A save runs in the
 * account's work scope, so it finishes even when the screen is left.
 */
internal class ComposerAutosave(
    private val scope: AccountScope,
    private val editor: ComposerEditor<ComposerDraft>,
) {
    private var pending: ComposerSave? = null
    private var job: Job? = null

    /** Captures the editor as it is now and saves it once typing settles. */
    fun schedule() {
        pending?.close()
        val capture = editor.captureSave()
        pending = capture
        job?.cancel()
        job =
            scope.work.launch {
                delay(AUTOSAVE_DELAY_MS)
                if (pending !== capture) return@launch
                pending = null
                saveNow(capture)
            }
    }

    /** Drops the save waiting for the debounce (a send takes the draft instead). */
    fun cancel() {
        pending?.close()
        pending = null
        job?.cancel()
    }

    /**
     * Starts the pending save now and returns what is still saving, or null when nothing is: the
     * work a successor composer of the same conversation must wait for.
     */
    fun flush(): Job? {
        val capture = pending
        pending = null
        return if (capture != null) {
            job?.cancel()
            scope.work.launch { saveNow(capture) }
        } else job?.takeIf { it.isActive }
    }

    /**
     * Saves [capture]. A refused save means another writer stored a draft since this one last read
     * it (its revision is stale): adopt the stored revision through the SDK's load, then save the
     * editor as it stands now, once, so what the person has is what lands. Any other failure leaves
     * the editor as it is; the next edit saves again.
     */
    private suspend fun saveNow(capture: ComposerSave) {
        try {
            editor.save(capture, nowMicros())
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            try {
                editor.load()
                editor.save(editor.captureSave(), nowMicros())
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {}
        }
    }
}
