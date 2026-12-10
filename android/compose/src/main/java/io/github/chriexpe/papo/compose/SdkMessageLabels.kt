package io.github.chriexpe.papo.compose

import androidx.compose.ui.graphics.Color
import com.papo.sdk.generated.*

/** Native labels over the supplied shared projection; no member lookup or content parsing. */
internal fun FfiMemberItem.displayName(): String =
    com.papo.sdk.generated.displayName(nickname, username) ?: ui(R.string.unknown)

internal fun FfiRgb.color(): Color = Color(red.toInt(), green.toInt(), blue.toInt())

internal fun sdkAuthorName(author: FfiAuthorIdentity, members: List<FfiMemberItem>): String =
    when (author) {
        is FfiAuthorIdentity.Person ->
            members.firstOrNull { it.id == author.userId }?.displayName() ?: ui(R.string.unknown)
        is FfiAuthorIdentity.External ->
            author.author.name?.takeIf { it.isNotBlank() } ?: ui(R.string.unknown)
        FfiAuthorIdentity.App -> "APP"
        FfiAuthorIdentity.Unavailable -> ui(R.string.unknown)
    }

/** The shared snippet has already removed concealed text and selected its media placeholder. */
internal fun sdkSnippetText(
    snippet: FfiSnippet,
    members: List<FfiMemberItem> = emptyList(),
): String =
    when (snippet) {
        is FfiSnippet.Text ->
            snippet.parts.joinToString("") {
                when (it) {
                    is FfiSnippetPart.Text -> it.text
                    is FfiSnippetPart.CustomEmoji -> it.raw
                    FfiSnippetPart.Spoiler -> ui(R.string.attachment_spoiler)
                    is FfiSnippetPart.Mention ->
                        when (val target = it.target) {
                            is FfiMentionTarget.User ->
                                "@${members.firstOrNull { member -> member.id == target.userId }?.displayName() ?: ui(R.string.unknown)}"
                            FfiMentionTarget.Everyone -> "@everyone"
                        }
                }
            }
        FfiSnippet.Gif -> "GIF"
        FfiSnippet.Image -> uiLabel("Image")
        FfiSnippet.Video -> uiLabel("Video")
        FfiSnippet.Audio -> uiLabel("Audio")
        is FfiSnippet.File -> snippet.name
        is FfiSnippet.Link -> snippet.title ?: snippet.domain.orEmpty()
        FfiSnippet.Empty -> ""
    }
