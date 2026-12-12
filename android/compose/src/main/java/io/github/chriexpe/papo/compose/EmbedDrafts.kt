package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiEmbedAuthorInput
import com.papo.sdk.generated.FfiEmbedFooterInput
import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.FfiEmbedInputIssue
import com.papo.sdk.generated.FfiEmbedMediaInput
import com.papo.sdk.generated.checkCustomEmbeds

/** An empty custom embed, as the editor's Add makes it. */
internal fun newEmbed(): FfiEmbedInput =
    FfiEmbedInput(null, null, null, null, null, null, null, null, null, null, null)

/** A typed value as the embed keeps it: blank is absent. */
internal fun typed(value: String): String? = value.takeIf { it.isNotBlank() }

/** The author block with one part changed; absent once every part is blank. */
internal fun FfiEmbedInput.withAuthor(
    name: String? = author?.name,
    url: String? = author?.url,
    icon: String? = author?.iconUrl,
): FfiEmbedInput =
    copy(
        author =
            if (name == null && url == null && icon == null) null
            else FfiEmbedAuthorInput(name, url, icon)
    )

/** The footer with its text changed; absent when blank. */
internal fun FfiEmbedInput.withFooter(text: String?): FfiEmbedInput =
    copy(footer = text?.let { FfiEmbedFooterInput(it) })

/** A picture or video taken from a typed link. */
internal fun linkedMedia(url: String, mime: String? = null): FfiEmbedMediaInput =
    FfiEmbedMediaInput(url, null, mime)

/** A picture taken from one of the message's files, by the name it is sent with. */
internal fun attachedMedia(name: String, mime: String): FfiEmbedMediaInput =
    FfiEmbedMediaInput(null, name, mime)

/** A message's file an embed can show, by the name it is sent with. */
internal data class EmbedFile(val name: String, val shown: String, val mime: String)

/**
 * The tray's files an embed may show: a spoiler stays behind its cover, so it is left out (the SDK
 * refuses a message whose card shows one).
 */
internal fun List<ComposerTile>.embedFiles(): List<EmbedFile> = filterNot {
    it.spoiler
}
    .map { EmbedFile(it.filename, it.filename, it.mime) }

/** The SDK's backend rules for `embeds` with these files. */
internal fun embedIssues(
    embeds: List<FfiEmbedInput>,
    files: List<EmbedFile>,
): List<FfiEmbedInputIssue> =
    if (embeds.isEmpty()) emptyList() else checkCustomEmbeds(embeds, files.map(EmbedFile::name))

/** Characters as the backend counts them (Unicode scalars). */
internal fun String.scalars(): Int = codePointCount(0, length)
