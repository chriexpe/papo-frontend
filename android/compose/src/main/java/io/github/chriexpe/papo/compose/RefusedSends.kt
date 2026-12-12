package io.github.chriexpe.papo.compose

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import com.papo.sdk.ComposerSubmission
import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOutgoingMessage
import com.papo.sdk.releaseAttachmentSources

/** What the composer holds after refused messages are put back in front of the current draft. */
internal class RefusedRestored(
    val draft: ComposerDraft,
    val tiles: List<ComposerTile>,
    val embeds: List<FfiEmbedInput>,
    val reply: String?,
    val tickets: List<ComposerSubmission<ComposerDraft>>,
    val payloads: List<FfiOutgoingMessage>,
)

/**
 * Messages the SDK definitely refused that newer typing kept the editor from taking back, oldest
 * first. Each ticket keeps its original payload until the person restores or discards it; nothing
 * is sent again by itself.
 */
internal class RefusedSends {
    private val tickets = mutableListOf<ComposerSubmission<ComposerDraft>>()

    var count by mutableIntStateOf(0)
        private set

    fun keep(ticket: ComposerSubmission<ComposerDraft>) {
        tickets += ticket
        count = tickets.size
    }

    fun discard() {
        tickets.forEach { it.close() }
        tickets.clear()
        count = 0
    }

    /**
     * Puts every held message together with the current draft: its text, mentions, files and cards
     * go before the current draft's, a reply stays unless none is open. Null when nothing is held.
     * The tickets stay open until [commit], once the combined draft is saved; [abandon] hands the
     * files taken for it back when it is not.
     */
    fun prepareRestore(
        current: ComposerDraft,
        tiles: List<ComposerTile>,
        embeds: List<FfiEmbedInput>,
        reply: String?,
        restoredTiles: (FfiOutgoingMessage) -> List<ComposerTile>,
    ): RefusedRestored? {
        if (tickets.isEmpty()) return null
        var text = ""
        var mentions = emptyList<ComposerMention>()
        var files = emptyList<ComposerTile>()
        var cards = emptyList<FfiEmbedInput>()
        var replyTo = reply
        val payloads = mutableListOf<FfiOutgoingMessage>()
        for (ticket in tickets) {
            val payload = ticket.snapshot()
            payloads += payload
            val before = ticket.original
            val offset = if (text.isEmpty()) 0 else text.length + 1
            text = if (text.isEmpty()) before.text else text + "\n" + before.text
            mentions = mentions + before.mentions.map { it.copy(start = it.start + offset) }
            files = files + restoredTiles(payload)
            cards = cards + payload.embeds
            if (replyTo == null) replyTo = (payload.replyTo as? FfiMessageTarget.Remote)?.id
        }
        val joined =
            when {
                current.text.isEmpty() -> text
                text.isEmpty() -> current.text
                else -> text + "\n" + current.text
            }
        val shifted = if (current.text.isEmpty() || text.isEmpty()) 0 else text.length + 1
        val merged =
            ComposerDraft(
                TextFieldValue(joined, TextRange(joined.length)),
                mentions + current.mentions.map { it.copy(start = it.start + shifted) },
            )
        return RefusedRestored(
            merged,
            files + tiles,
            cards + embeds,
            replyTo,
            tickets.toList(),
            payloads,
        )
    }

    /** The combined draft is saved: the held messages are in it now, and their tickets close. */
    fun commit(restored: RefusedRestored) {
        restored.tickets.forEach { it.close() }
        tickets.removeAll(restored.tickets.toSet())
        count = tickets.size
    }

    /** The combined draft was refused: the files taken for it are released, the tickets stay. */
    fun abandon(restored: RefusedRestored) {
        restored.payloads.forEach { runCatching { it.releaseAttachmentSources() } }
    }
}
