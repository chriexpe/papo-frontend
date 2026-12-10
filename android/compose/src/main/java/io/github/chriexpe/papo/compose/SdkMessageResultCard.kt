@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import java.text.SimpleDateFormat
import java.util.Date

/** The original result-card geometry over the same SDK rich leaves as the conversation. */
@Composable
internal fun SdkMessageResultCard(
    owner: SdkSessionOwner,
    message: FfiMessage,
    channelName: String,
    members: List<FfiMemberItem>,
    pinned: Boolean,
    onOpen: () -> Unit,
    onActions: () -> Unit,
    onProfile: (String) -> Unit,
    onExternal: (FfiExternalAuthor, FfiAvatarOwner?) -> Unit,
    onSticker: (String) -> Unit,
    observeSource: suspend () -> FfiSourceMessageSubscription,
    tag: String,
) {
    val view = remember(message) { message.snapshot() }
    val catalog by rememberSdkEmojiCatalog(owner)
    val content =
        remember(message, catalog) {
            catalog?.parse(view.content.orEmpty()) ?: parseMessageContent(view.content.orEmpty())
        }
    DisposableEffect(content) { onDispose { content.close() } }
    val author = sdkAuthorName(view.author, members)
    val person = (view.author as? FfiAuthorIdentity.Person)?.userId
    val external = (view.author as? FfiAuthorIdentity.External)?.author
    val date =
        remember(view.createdAt, AppLanguage.locale) {
            sdkMessageTime(view.createdAt)
                ?.let {
                    SimpleDateFormat("dd MMM yyyy · HH:mm", AppLanguage.locale).format(Date(it))
                }
                .orEmpty()
        }
    val openMedia = LocalOpenSdkMedia.current
    Column(
        Modifier.fillMaxWidth()
            .padding(horizontal = 4.dp, vertical = 6.dp)
            .testTag(tag)
            .clip(RoundedCornerShape(18.dp))
            .background(MaterialTheme.colorScheme.surfaceContainerLow)
            .combinedClickable(
                onClick = onOpen,
                onClickLabel = ui(R.string.go_to_original_message),
                onLongClick = onActions,
                onLongClickLabel = ui(R.string.message_actions),
            )
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            val click: (() -> Unit)? =
                when {
                    external != null -> ({ onExternal(external, view.avatar) })
                    person != null -> ({ onProfile(person) })
                    else -> null
                }
            val authorAction =
                if (click != null)
                    Modifier.combinedClickable(onClick = click, onLongClick = onActions)
                else Modifier
            Box(Modifier.size(48.dp).then(authorAction), contentAlignment = Alignment.Center) {
                SdkAvatar(owner, view.avatar, author, Modifier.size(40.dp))
            }
            Box(
                Modifier.weight(1f).heightIn(min = 48.dp).then(authorAction),
                contentAlignment = Alignment.CenterStart,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        author,
                        color =
                            members.firstOrNull { it.id == person }?.nameColour?.color()
                                ?: MaterialTheme.colorScheme.onSurface,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.weight(1f, false),
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (external != null || view.author == FfiAuthorIdentity.App) AppBadge()
                    if (pinned)
                        Icon(
                            Icons.Outlined.PushPin,
                            ui(R.string.pinned_message),
                            Modifier.size(14.dp),
                            tint = MaterialTheme.colorScheme.primary,
                        )
                }
            }
            Text(
                date,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 2,
                modifier = Modifier.widthIn(max = 100.dp),
            )
        }
        if (channelName.isNotBlank())
            Text(
                "#$channelName",
                Modifier.padding(start = 58.dp),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.primary,
            )
        Column(
            verticalArrangement = Arrangement.spacedBy(LocalMessageAppearance.current.contentGap)
        ) {
            if (!view.hidesText)
                MessageText(
                    content,
                    owner.session,
                    members,
                    onProfile = onProfile,
                    onSticker = onSticker,
                )
            SdkMessageMedia(owner, message, { openMedia(message, it, observeSource) }, onActions)
        }
    }
}
