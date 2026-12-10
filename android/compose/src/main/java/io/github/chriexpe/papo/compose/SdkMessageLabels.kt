package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Reply
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

@Composable
internal fun SdkMessageAvatar(
    session: FfiSession,
    owner: FfiAvatarOwner?,
    name: String,
    modifier: Modifier,
) {
    when (owner) {
        is FfiAvatarOwner.User -> SdkUserAvatar(session, owner.userId, name, modifier)
        is FfiAvatarOwner.Webhook ->
            Box(modifier) {
                Avatar(name, Modifier.fillMaxSize())
                MediaImage(
                    SdkMediaInput.Source(session, FfiMediaSource.WebhookAvatar(owner.webhookId)),
                    name,
                )
            }
        else -> Avatar(name, modifier)
    }
}

@Composable
internal fun sdkAuthorPrefix(
    name: String,
    colour: Color,
    app: Boolean,
    onOpen: () -> Unit,
): MessageTextPrefix {
    val text = buildAnnotatedString {
        withLink(
            LinkAnnotation.Clickable(
                "author",
                TextLinkStyles(SpanStyle(color = colour, fontWeight = FontWeight.SemiBold)),
            ) {
                onOpen()
            }
        ) {
            append(name)
        }
        if (app) {
            append(" ")
            appendInlineContent("compact-app-badge", "APP")
        }
        append("  ")
    }
    val inline =
        if (!app) emptyMap()
        else {
            val density = LocalDensity.current
            val measured =
                rememberTextMeasurer()
                    .measure(
                        "APP",
                        style =
                            MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.Bold),
                    )
                    .size
            val width = with(density) { (measured.width + 2 * 5.dp.roundToPx() + 2).toSp() }
            val height = with(density) { (measured.height + 2 * 2.dp.roundToPx() + 2).toSp() }
            mapOf(
                "compact-app-badge" to
                    InlineTextContent(
                        Placeholder(width, height, PlaceholderVerticalAlign.TextCenter)
                    ) {
                        AppBadge()
                    }
            )
        }
    return MessageTextPrefix(text, inline)
}

@Composable
internal fun SdkReplyPreview(
    id: String,
    reply: FfiReplyOriginal?,
    members: List<FfiMemberItem>,
    onJump: () -> Unit,
) {
    val snippet =
        remember(reply) {
            (reply as? FfiReplyOriginal.Held)?.let { it.message.snippet(it.content) }
        }
    Row(
        Modifier.testTag("reply-preview-$id")
            .clickable(onClickLabel = ui(R.string.open_original_message), onClick = onJump)
            .background(MaterialTheme.colorScheme.surfaceContainer, RoundedCornerShape(8.dp))
            .padding(8.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(
            Icons.Outlined.Reply,
            null,
            Modifier.size(16.dp),
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Text(
            sdkSnippetText(snippet, members),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

internal fun sdkSnippetText(snippet: FfiSnippet?, members: List<FfiMemberItem>): String =
    when (snippet) {
        is FfiSnippet.Text ->
            snippet.parts.joinToString("") { part ->
                when (part) {
                    is FfiSnippetPart.Text -> part.text
                    is FfiSnippetPart.CustomEmoji -> part.raw
                    is FfiSnippetPart.Mention ->
                        when (val target = part.target) {
                            is FfiMentionTarget.User ->
                                members
                                    .firstOrNull { it.id == target.userId }
                                    ?.displayName()
                                    ?.let { "@$it" } ?: ui(R.string.unknown)
                            FfiMentionTarget.Everyone -> "@everyone"
                        }
                    FfiSnippetPart.Spoiler -> ui(R.string.attachment_spoiler)
                }
            }
        FfiSnippet.Gif -> "GIF"
        FfiSnippet.Image -> uiLabel("Image")
        FfiSnippet.Video -> uiLabel("Video")
        FfiSnippet.Audio -> uiLabel("Audio")
        is FfiSnippet.File -> snippet.name
        is FfiSnippet.Link -> snippet.title ?: snippet.domain ?: uiLabel("Link")
        else -> ui(R.string.reply_to_an_earlier_message)
    }
