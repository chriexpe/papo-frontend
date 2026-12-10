package io.github.chriexpe.papo.compose

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import com.papo.sdk.generated.*
import com.papo.sdk.releaseAttachmentSources
import java.util.UUID

/** Native tile identity and presentation only. The payload owns the SDK source capability. */
internal data class ComposerAttachment(
    val input: FfiOutgoingAttachment,
    val key: String = UUID.randomUUID().toString(),
    val problem: Int? =
        when (input.payload) {
            FfiAttachmentPayload.Released,
            is FfiAttachmentPayload.Observed -> R.string.sdk_outgoing_attachment_lost
            FfiAttachmentPayload.Unsupported -> R.string.sdk_outgoing_unsupported
            else -> null
        },
)

/** The immutable native editor value captured by ComposerEditor before any send suspension. */
internal data class SdkComposerDraft(
    val text: ComposerDraft = ComposerDraft(),
    val reply: FfiMessageTarget? = null,
    val embeds: List<FfiEmbedInput> = emptyList(),
    val attachments: List<ComposerAttachment> = emptyList(),
    val gif: FfiGif? = null,
    val emoji: List<String> = emptyList(),
) {
    val hasContent: Boolean
        get() = text.text.isNotBlank() || embeds.isNotEmpty() || attachments.isNotEmpty()

    val copying: Boolean
        get() = attachments.any { it.input.payload is FfiAttachmentPayload.Pending }

    fun outgoing(normalize: Boolean = false): FfiOutgoingMessage {
        val encoded = encodeComposerMentions(text.text, text.sdkMentions())
        return FfiOutgoingMessage(
            content = if (normalize) normalizeFencedCodeBlocks(encoded) else encoded,
            replyTo = reply,
            embeds = embeds,
            attachments = attachments.map { it.input },
            gif = gif,
            emoji = emoji,
        )
    }

    fun body() = FfiDraftBody(outgoing(), text.mentions.map { it.userId }.distinct())

    /** A captured ticket supplies fresh pins; never reuse disposed original tile handles. */
    fun restored(payload: FfiOutgoingMessage): SdkComposerDraft =
        copy(
            reply = payload.replyTo,
            embeds = payload.embeds,
            attachments =
                payload.attachments.mapIndexed { index, input ->
                    ComposerAttachment(
                        input,
                        attachments.getOrNull(index)?.key ?: UUID.randomUUID().toString(),
                    )
                },
            gif = payload.gif,
            emoji = payload.emoji,
        )

    fun releaseSources() {
        FfiOutgoingMessage("", null, emptyList(), attachments.map { it.input }, null, emptyList())
            .releaseAttachmentSources()
    }
}

internal fun ComposerDraft.sdkMentions(): List<FfiComposerMention> =
    mentions
        .filter { it.valid(text) }
        .map {
            FfiComposerMention(
                it.userId,
                FfiTextRange(it.start.toULong(), it.end.toULong()),
                "@${it.label}",
            )
        }

internal fun FfiDecodedMentions.nativeDraft(): ComposerDraft =
    ComposerDraft(
        TextFieldValue(text, TextRange(text.length)),
        bindings.map {
            ComposerMention(it.range.start.toInt(), it.text.removePrefix("@"), it.userId, true)
        },
    )

internal fun FfiSession.nativeDraft(message: FfiOutgoingMessage): SdkComposerDraft =
    SdkComposerDraft(
        text = decodeComposerMentions(message.content).nativeDraft(),
        reply = message.replyTo,
        embeds = message.embeds,
        attachments = message.attachments.map { ComposerAttachment(it) },
        gif = message.gif,
        emoji = message.emoji,
    )

internal fun ComposerDraft.sdkAnalysis(): FfiComposerAnalysis =
    if (!text.validUnicode() || !text.validUtf16Boundary(value.selection.end))
        FfiComposerAnalysis(emptyList(), null, null)
    else analyzeComposer(text, value.selection.end.toULong(), sdkMentions())

internal fun FfiComposerAnalysis.nativePreview(
    highlightEveryone: Boolean = false
): List<ComposerMarkdownSpan> = preview.mapNotNull { span ->
    val kind =
        when (span.kind) {
            is FfiPreviewKind.Heading -> "heading"
            FfiPreviewKind.Bold -> "bold"
            FfiPreviewKind.Italic -> "italic"
            FfiPreviewKind.Strikethrough -> "strike"
            FfiPreviewKind.Code -> "code"
            FfiPreviewKind.CodeBlock -> "code-block"
            FfiPreviewKind.Spoiler -> "spoiler"
            FfiPreviewKind.Link -> "link"
            FfiPreviewKind.BlockQuote -> "quote"
            is FfiPreviewKind.Mention -> {
                if (
                    (span.kind as FfiPreviewKind.Mention).target == FfiMentionTarget.Everyone &&
                        highlightEveryone
                )
                    "mention"
                else return@mapNotNull null // Native bound person pills retain their own paint.
            }
        }
    ComposerMarkdownSpan(
        kind,
        span.range.start.toInt(),
        span.range.end.toInt(),
        (span.kind as? FfiPreviewKind.Heading)?.level?.toInt() ?: 0,
    )
}

/** The shared query owns replacement boundaries; this only updates native selection/bindings. */
internal fun ComposerDraft.insertSdk(
    query: FfiComposerQuery?,
    token: String,
    mention: FfiMentionSuggestion? = null,
): ComposerDraft {
    val start = query?.range?.start?.toInt() ?: value.selection.min
    var end = query?.range?.end?.toInt() ?: value.selection.max
    while (end < text.length && (text[end] == ' ' || text[end] == '\t')) end++
    // Holding an author's name inserts at the caret without a completion query. Preserve the
    // original native editor's separating space so the admitted person stays a valid binding.
    val prefix =
        if (query == null && mention != null && start > 0 && !text[start - 1].isWhitespace()) " "
        else ""
    val inserted = "$prefix$token "
    val next = text.replaceRange(start, end, inserted)
    val edited = edited(TextFieldValue(next, TextRange(start + inserted.length)))
    val target = mention?.target as? FfiMentionTarget.User ?: return edited
    return edited.copy(
        mentions =
            edited.mentions + ComposerMention(start + prefix.length, mention.name, target.userId)
    )
}

/** Generated wrappers are ownership pins; variant-record equality cannot establish aliasing. */
internal fun sameComposerSource(a: FfiAttachmentPayload, b: FfiAttachmentPayload): Boolean =
    composerSource(a) === composerSource(b)

private fun composerSource(payload: FfiAttachmentPayload): Any? =
    when (payload) {
        is FfiAttachmentPayload.Staged -> payload.file
        is FfiAttachmentPayload.Pending -> payload.file
        is FfiAttachmentPayload.Prepared -> payload.file
        is FfiAttachmentPayload.Snapshot -> payload.file
        else -> null
    }

internal fun releaseComposerAttachments(inputs: List<FfiOutgoingAttachment>) {
    FfiOutgoingMessage("", null, emptyList(), inputs, null, emptyList()).releaseAttachmentSources()
}
