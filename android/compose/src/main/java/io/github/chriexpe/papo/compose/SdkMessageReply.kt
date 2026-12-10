package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Reply
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

/**
 * Original reply geometry; only the SDK's held original supplies author, snippet and exact cursor.
 */
@Composable
internal fun SdkMessageReply(
    id: String,
    original: FfiReplyOriginal?,
    remoteId: String?,
    members: List<FfiMemberItem>,
    onJump: (FfiTimelineOpen) -> Unit,
) {
    val held = original as? FfiReplyOriginal.Held
    val view = remember(held?.message) { held?.message?.snapshot() }
    val snippet =
        remember(held, members) {
            held?.let { sdkSnippetText(it.message.snippet(it.content), members) }
        }
    val target =
        remember(original, remoteId, view?.createdAt) {
            when {
                held != null && !view?.createdAt.isNullOrBlank() ->
                    FfiTimelineOpen.Focused(FfiHistoryCursor(view!!.createdAt!!, held.id))
                held != null -> FfiTimelineOpen.FocusedAt(held.id)
                original is FfiReplyOriginal.Local -> null
                !remoteId.isNullOrBlank() -> FfiTimelineOpen.FocusedAt(remoteId)
                else -> null
            }
        }
    val text =
        if (original == FfiReplyOriginal.Deleted) ui(R.string.sdk_reply_deleted)
        else snippet?.takeIf { it.isNotBlank() } ?: ui(R.string.reply_to_an_earlier_message)
    NativeMessageReply(
        id,
        text,
        view?.let { sdkAuthorName(it.author, members) },
        target != null,
    ) {
        target?.let(onJump)
    }
}

/** Original reply decoration over already-resolved native text, including local sample rows. */
@Composable
internal fun NativeMessageReply(
    id: String,
    text: String,
    author: String?,
    canOpen: Boolean,
    onOpen: () -> Unit,
) {
    val compact = LocalMessageAppearance.current.extraCompact
    val color = MaterialTheme.colorScheme.outlineVariant
    Row(
        Modifier.testTag("reply-preview-$id")
            .then(
                if (compact)
                    Modifier.drawBehind {
                        val left = -12.dp.toPx()
                        val middle = size.height / 2
                        drawPath(
                            Path().apply {
                                moveTo(left, size.height)
                                lineTo(left, middle + 4.dp.toPx())
                                quadraticBezierTo(left, middle, left + 4.dp.toPx(), middle)
                                lineTo(0f, middle)
                            },
                            color,
                            style = Stroke(1.dp.toPx()),
                        )
                    }
                else Modifier.clip(RoundedCornerShape(8.dp))
            )
            .clickable(
                enabled = canOpen,
                role = Role.Button,
                onClickLabel = ui(R.string.open_original_message),
            ) {
                onOpen()
            }
            .then(
                if (compact) Modifier
                else Modifier.background(MaterialTheme.colorScheme.surfaceContainer).padding(8.dp)
            ),
        verticalAlignment = if (compact) Alignment.CenterVertically else Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(if (compact) 4.dp else 6.dp),
    ) {
        Icon(
            Icons.Outlined.Reply,
            null,
            Modifier.size(if (compact) 12.dp else 16.dp),
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Text(
            buildAnnotatedString {
                if (compact && author != null) {
                    withStyle(SpanStyle(fontWeight = FontWeight.Medium)) {
                        append(author)
                    }
                    append("  ")
                }
                append(text)
            },
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = if (compact) 1 else 2,
            overflow = TextOverflow.Ellipsis,
            lineHeight =
                if (compact) LocalMessageAppearance.current.lineHeight
                else MaterialTheme.typography.bodySmall.lineHeight,
        )
    }
}
