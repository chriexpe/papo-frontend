package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.sp
import com.papo.sdk.generated.*

/** Native reveal state never changes the SDK tree or grants media admission to concealed links. */
@Composable
internal fun MessageInlines(
    inlines: List<FfiInline>,
    session: FfiSession?,
    members: List<FfiMemberItem> = emptyList(),
    style: TextStyle =
        MaterialTheme.typography.bodyLarge.copy(
            lineHeight = LocalMessageAppearance.current.lineHeight
        ),
    textAlign: TextAlign = TextAlign.Start,
    prefix: MessageTextPrefix? = null,
    onProfile: (String) -> Unit = {},
    onSticker: (String) -> Unit = {},
) {
    var revealed by remember(inlines) { mutableStateOf(emptySet<String>()) }
    val primary = MaterialTheme.colorScheme.primary
    val codeColor = MaterialTheme.colorScheme.surfaceContainerHighest
    val openProfile by rememberUpdatedState(onProfile)
    val openSticker by rememberUpdatedState(onSticker)
    val custom = visibleCustomEmoji(inlines, revealed)
    val jumbo =
        prefix == null &&
            !LocalMessageAppearance.current.extraCompact &&
            inlines.count { it is FfiInline.CustomEmoji } in 1..3 &&
            inlines.all { it is FfiInline.CustomEmoji || it is FfiInline.Text && it.text.isBlank() }
    val size = if (jumbo) 72.sp else 24.sp
    val images =
        prefix?.inline.orEmpty() +
            custom.associate { emoji ->
                emoji.id to
                    InlineTextContent(
                        Placeholder(size, size, PlaceholderVerticalAlign.TextCenter)
                    ) {
                        Box(
                            Modifier.fillMaxSize().testTag("message-sticker-${emoji.id}").clickable(
                                onClickLabel = ui(R.string.view_sticker_1_s, emoji.raw)
                            ) {
                                openSticker(emoji.id)
                            },
                            contentAlignment = Alignment.Center,
                        ) {
                            if (session != null)
                                MediaImage(
                                    SdkMediaInput.Source(
                                        requireSdkMediaOwner(session),
                                        FfiMediaSource.Attachment(emoji.id),
                                    ),
                                    emoji.raw,
                                )
                            else Text(":${emoji.raw}:")
                        }
                    }
            }
    val text = buildAnnotatedString {
        prefix?.let { append(it.text) }
        fun appendNodes(nodes: List<FfiInline>, parent: String) {
            nodes.forEachIndexed { index, node ->
                val path = "$parent/$index"
                when (node) {
                    is FfiInline.Text ->
                        withStyle(node.style.span()) {
                            if (node.link == null) append(node.text)
                            else
                                withLink(
                                    LinkAnnotation.Url(
                                        node.link!!,
                                        TextLinkStyles(SpanStyle(color = primary)),
                                    )
                                ) {
                                    append(node.text)
                                }
                        }
                    is FfiInline.Code ->
                        withStyle(
                            SpanStyle(fontFamily = FontFamily.Monospace, background = codeColor)
                        ) {
                            append(node.text)
                        }
                    FfiInline.LineBreak -> append('\n')
                    is FfiInline.Spoiler -> {
                        if (path in revealed) appendNodes(node.children, path)
                        else
                            withLink(
                                LinkAnnotation.Clickable(
                                    "spoiler:$path",
                                    TextLinkStyles(
                                        SpanStyle(color = primary, background = codeColor)
                                    ),
                                ) {
                                    revealed = revealed + path
                                }
                            ) {
                                append(ui(R.string.attachment_spoiler))
                            }
                    }
                    is FfiInline.CustomEmoji -> {
                        if (custom.any { it.id == node.id }) appendInlineContent(node.id, node.raw)
                        else append(node.raw)
                    }
                    is FfiInline.Mention ->
                        withStyle(node.style.span().copy(fontWeight = FontWeight.Bold)) {
                            when (val target = node.target) {
                                is FfiMentionTarget.User ->
                                    withLink(
                                        LinkAnnotation.Clickable(
                                            "profile:${target.userId}",
                                            TextLinkStyles(
                                                SpanStyle(
                                                    color = primary,
                                                    fontWeight = FontWeight.Bold,
                                                )
                                            ),
                                        ) {
                                            openProfile(target.userId)
                                        }
                                    ) {
                                        val member = members.firstOrNull { it.id == target.userId }
                                        append(member?.displayName()?.let { "@$it" } ?: node.raw)
                                    }
                                FfiMentionTarget.Everyone ->
                                    withStyle(
                                        SpanStyle(
                                            color = primary,
                                            background = primary.copy(alpha = .12f),
                                        )
                                    ) {
                                        append(node.raw)
                                    }
                            }
                        }
                }
            }
        }
        appendNodes(inlines, "")
    }
    if (text.isNotEmpty())
        Text(
            text,
            inlineContent = images,
            style = style,
            lineHeight = if (jumbo) 80.sp else style.lineHeight,
            textAlign = textAlign,
            modifier = if (textAlign != TextAlign.Start) Modifier.fillMaxWidth() else Modifier,
        )
}

private fun FfiTextStyle.span() =
    SpanStyle(
        fontWeight = if (bold) FontWeight.Bold else null,
        fontStyle = if (italic) FontStyle.Italic else null,
        textDecoration = if (strikethrough) TextDecoration.LineThrough else null,
    )

private fun visibleCustomEmoji(
    nodes: List<FfiInline>,
    revealed: Set<String>,
    parent: String = "",
): List<FfiInline.CustomEmoji> = buildList {
    nodes.forEachIndexed { index, node ->
        when (node) {
            is FfiInline.CustomEmoji -> add(node)
            is FfiInline.Spoiler -> {
                val path = "$parent/$index"
                if (path in revealed) addAll(visibleCustomEmoji(node.children, revealed, path))
            }
            else -> Unit
        }
    }
}
