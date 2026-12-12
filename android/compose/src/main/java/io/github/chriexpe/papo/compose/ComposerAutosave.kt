package io.github.chriexpe.papo.compose

import com.papo.sdk.ComposerEditor
import com.papo.sdk.ComposerSave
import com.papo.sdk.generated.FfiOutgoingException
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How long typing settles before the draft is saved; the capture is taken at the edit itself. */
private const val AUTOSAVE_DELAY_MS = 400L

/**
 * The debounced saving of one conversation's draft through its [editor]. A save runs in [work], so
 * it finishes even when the screen is left.
 */
internal class ComposerAutosave(
    private val work: CoroutineScope,
    private val editor: ComposerEditor<ComposerBody>,
) {
    private var pending: ComposerSave? = null
    private var job: Job? = null

    // The last save the SDK did not take (other than as stale): the editor holds edits no saved
    // draft has, until a later save or a send supersedes them.
    private var unsaved = false

    /** Captures the editor as it is now and saves it once typing settles. */
    fun schedule() {
        pending?.close()
        val capture = editor.captureSave()
        pending = capture
        job?.cancel()
        job = work.launch {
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
        unsaved = false
        job?.cancel()
    }

    /**
     * Starts the pending save now (the screen was left), without waiting for the debounce; with
     * none pending, saves the editor again if the last save failed.
     */
    fun flush() {
        val capture = pending ?: if (unsaved) editor.captureSave() else return
        pending = null
        job?.cancel()
        job = work.launch { saveNow(capture) }
    }

    /**
     * Saves the editor as it is now, in place of any save waiting, and says whether the SDK took
     * it. A caller that must know (a draft put together from refused messages) uses this.
     */
    suspend fun saveChecked(): Boolean {
        cancel()
        val capture = editor.captureSave()
        return try {
            editor.save(capture, nowMicros())
            true
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            unsaved = true
            false
        }
    }

    /**
     * Saves [capture]. Only a save the SDK refuses as stale (another writer stored a draft since
     * this one last read it) adopts the stored revision and saves the editor as it stands now,
     * once. Any other failure leaves the editor as it is and is remembered: the next edit saves
     * again, and so does leaving the screen.
     */
    private suspend fun saveNow(capture: ComposerSave) {
        unsaved =
            try {
                editor.save(capture, nowMicros())
                false
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: FfiOutgoingException.StaleDraft) {
                try {
                    editor.load()
                    editor.save(editor.captureSave(), nowMicros())
                    false
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (_: Exception) {
                    true
                }
            } catch (_: Exception) {
                true
            }
    }
}
