package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.Color
import com.papo.sdk.generated.*

/** Read-only sample messages reuse the exact native frame, tree renderer and reply decoration. */
@Composable
internal fun SdkExploreMessage(
    item: FfiLocalSampleItem.Message,
    previous: FfiLocalSampleItem.Message?,
    highlighted: Boolean,
    onOriginal: (String) -> Unit,
    onOpenMedia: (ExploreMedia) -> Unit,
    onUnavailable: () -> Unit,
) {
    val view = remember(item.message) { item.message.snapshot() }
    val before = remember(previous?.message) { previous?.message?.snapshot() }
    val person =
        (view.author as? FfiAuthorIdentity.Person)?.userId?.let { id ->
            explorePeople.firstOrNull { it.id == id }
        }
    val external = (view.author as? FfiAuthorIdentity.External)?.author
    val name = external?.name ?: person?.name ?: ui(R.string.unknown)
    val at = remember(view.createdAt) { sdkMessageTime(view.createdAt) }
    val beforeAt = remember(before?.createdAt) { sdkMessageTime(before?.createdAt) }
    val held = item.reply as? FfiReplyOriginal.Held
    val original = remember(held?.message) { held?.message?.snapshot() }
    val replyText = remember(held) { held?.let { sdkSnippetText(it.message.snippet(it.content)) } }
    val originalAuthor =
        (original?.author as? FfiAuthorIdentity.Person)?.userId?.let { id ->
            explorePeople.firstOrNull { it.id == id }?.name
        }
    val appearance = LocalMessageAppearance.current
    SdkMessageFrame(
        owner = null,
        id = item.id,
        author = name,
        avatar = null,
        authorColor =
            if (person?.number == 2) Color(0xFF67B989) else MaterialTheme.colorScheme.onSurface,
        external = external != null || view.author == FfiAuthorIdentity.App,
        time = sdkDisplayTime(at),
        edited = !view.editedAt.isNullOrBlank(),
        grouped = appearance.grouped && sdkMessagesGroup(before, view),
        afterMedia =
            before?.let { !it.attachments.isNullOrEmpty() || !it.embeds.isNullOrEmpty() } == true,
        highlight = highlighted,
        onAuthor = onUnavailable,
        onMention = onUnavailable,
        onActions = onUnavailable,
        showCompactTime = at == null || beforeAt == null || at / 60_000 != beforeAt / 60_000,
        hasReply = item.reply != null || view.replyTo != null,
        reply = {
            NativeMessageReply(
                item.id,
                if (item.reply == FfiReplyOriginal.Deleted) ui(R.string.sdk_reply_deleted)
                else
                    replyText?.takeIf { it.isNotBlank() }
                        ?: ui(R.string.reply_to_an_earlier_message),
                originalAuthor,
                view.replyTo != null,
            ) {
                view.replyTo?.let(onOriginal)
            }
        },
        content = { prefix ->
            Column(verticalArrangement = Arrangement.spacedBy(appearance.contentGap)) {
                if (!view.hidesText)
                    MessageText(
                        item.content,
                        null,
                        emptyList(),
                        prefix,
                        { onUnavailable() },
                        { onUnavailable() },
                    )
                else if (prefix != null) MarkdownPrefix(prefix)
                ExploreMessageMedia(item.message, onOpenMedia, onUnavailable)
            }
        },
        avatarContent = { ExploreAvatar(name, person?.portrait == true || external != null, it) },
    )
}
