package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import com.papo.sdk.generated.*

/**
 * Native local-echo row over the committed intent; a confirmed receipt supplies its own payload.
 */
@Composable
internal fun SdkOutgoingRow(
    session: FfiSession,
    item: FfiTimelineItem.LocalEcho,
    members: List<FfiMemberItem>,
    onProfile: (String) -> Unit,
    onExternal: (FfiExternalAuthor, FfiAvatarOwner?) -> Unit,
    onSticker: (String) -> Unit,
    onJump: (FfiTimelineOpen) -> Unit,
    observeSource: suspend (FfiMessage) -> FfiSourceMessageSubscription,
    onActions: () -> Unit,
    status: @Composable () -> Unit,
) {
    val owner = requireSdkMediaOwner(session)
    val payload = (item.operation.kind as? FfiOperationKind.Message)?.message ?: return
    val receipt = item.operation.message
    val view = remember(receipt) { receipt?.snapshot() }
    val account = remember(owner) { session.account() }
    val catalog by rememberSdkEmojiCatalog(owner)
    val text = if (view != null) view.content.orEmpty() else payload.content
    val parsed = remember(text, catalog) { catalog?.parse(text) ?: parseMessageContent(text) }
    DisposableEffect(parsed) { onDispose { parsed.close() } }
    val author = view?.author ?: FfiAuthorIdentity.Person(account.userId)
    val name = sdkAuthorName(author, members)
    val person = (author as? FfiAuthorIdentity.Person)?.userId
    val color =
        members.firstOrNull { it.id == person }?.nameColour?.color()
            ?: MaterialTheme.colorScheme.onSurface
    val remoteReply =
        if (view != null) view.replyTo else (payload.replyTo as? FfiMessageTarget.Remote)?.id
    val at =
        if (view != null) sdkMessageTime(view.createdAt) else item.operation.createdAtUs / 1_000
    val external = (author as? FfiAuthorIdentity.External)?.author
    val openMedia = LocalOpenSdkMedia.current
    SdkMessageFrame(
        owner = owner,
        id = item.id,
        author = name,
        avatar = if (view != null) view.avatar else FfiAvatarOwner.User(account.userId),
        authorColor = color,
        external = author is FfiAuthorIdentity.External || author == FfiAuthorIdentity.App,
        time = sdkDisplayTime(at),
        edited = !view?.editedAt.isNullOrBlank(),
        onAuthor =
            if (external != null) ({ onExternal(external, view?.avatar) })
            else person?.let { { onProfile(it) } },
        onActions = onActions,
        onClick = onActions,
        hasReply =
            if (view != null) !view.replyTo.isNullOrBlank()
            else item.reply != null || payload.replyTo != null,
        reply = { SdkMessageReply(item.id, item.reply, remoteReply, members, onJump) },
        content = { prefix ->
            Column(
                verticalArrangement =
                    Arrangement.spacedBy(LocalMessageAppearance.current.contentGap)
            ) {
                if (view?.hidesText != true)
                    MessageText(parsed, session, members, prefix, onProfile, onSticker)
                else if (prefix != null) MarkdownPrefix(prefix)
                if (receipt != null)
                    SdkMessageMedia(
                        owner,
                        receipt,
                        { media -> openMedia(receipt, media) { observeSource(receipt) } },
                        onActions,
                    )
                else {
                    payload.attachments.forEachIndexed { index, attachment ->
                        key(item.id, index) {
                            SdkOutgoingAttachment(
                                owner,
                                item.id,
                                index.toUInt(),
                                attachment,
                                onActions,
                            )
                        }
                    }
                    payload.embeds.forEach { SdkOutgoingEmbedText(it) }
                }
            }
        },
        afterContent = status,
    )
}
