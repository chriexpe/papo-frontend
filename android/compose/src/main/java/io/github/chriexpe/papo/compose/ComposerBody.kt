package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOutgoingMessage
import java.util.UUID

/**
 * Everything one conversation's unsent message holds, as one immutable value: the text with its
 * mentions, the reply, the files and the custom embeds. The composer's editor holds exactly this,
 * so every change to any part is an edit the SDK orders and saves.
 */
internal data class ComposerBody(
    val draft: ComposerDraft = ComposerDraft(),
    /** The message being replied to, by its backend id. */
    val reply: String? = null,
    /** The files to send with the text, in order. */
    val tiles: List<ComposerTile> = emptyList(),
    /** The custom embeds to send with the text, in order. */
    val embeds: List<FfiEmbedInput> = emptyList(),
) {
    val isEmpty: Boolean
        get() = draft.text.isEmpty() && reply == null && tiles.isEmpty() && embeds.isEmpty()

    /**
     * This body with the reply, files and embeds of [payload] (a saved or refused message), whose
     * file handles are the fresh ones the SDK gave for it.
     */
    fun withPayloadOf(payload: FfiOutgoingMessage): ComposerBody =
        copy(
            reply = payload.replyId(),
            tiles = restoredTiles(payload),
            embeds = payload.embeds,
        )
}

/** The message a payload replies to, by its backend id. */
internal fun FfiOutgoingMessage.replyId(): String? = (replyTo as? FfiMessageTarget.Remote)?.id

/** A saved or refused message's files, back in the tray without their thumbnails. */
internal fun restoredTiles(message: FfiOutgoingMessage): List<ComposerTile> =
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
