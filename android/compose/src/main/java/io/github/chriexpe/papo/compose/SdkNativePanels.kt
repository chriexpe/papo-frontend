package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import com.papo.sdk.generated.FfiAvatarOwner
import com.papo.sdk.generated.FfiExternalAuthor

/** Native overlay selection captures the original owner and its existing navigation intent. */
internal sealed class SdkNativePanel(
    val owner: SdkSessionOwner,
    val route: SdkConversationRoute,
) {
    class Profile(owner: SdkSessionOwner, route: SdkConversationRoute, val id: String) :
        SdkNativePanel(owner, route)

    class External(
        owner: SdkSessionOwner,
        route: SdkConversationRoute,
        val author: FfiExternalAuthor,
        val avatar: FfiAvatarOwner?,
    ) : SdkNativePanel(owner, route)

    class Members(owner: SdkSessionOwner, route: SdkConversationRoute) :
        SdkNativePanel(owner, route)

    class Options(
        owner: SdkSessionOwner,
        route: SdkConversationRoute,
        val target: SdkConversationTarget,
    ) : SdkNativePanel(owner, route)
}

@Composable
internal fun SdkNativePanelContent(
    panel: SdkNativePanel,
    onDismiss: () -> Unit,
    onProfile: (SdkSessionOwner, String, SdkConversationRoute) -> Unit,
    beginMessage: () -> Long,
    currentMessage: (Long) -> Boolean,
    feedback: (String) -> Unit,
) {
    val owner = panel.owner
    if (!panel.route.isCurrent()) return
    CompositionLocalProvider(
        LocalSdkSessionOwner provides owner,
        LocalViewModelStoreOwner provides owner,
    ) {
        SdkAccountPresentation(owner) {
            when (panel) {
                is SdkNativePanel.Profile ->
                    SdkProfileSheet(
                        owner,
                        panel.id,
                        onMessageRequested = beginMessage,
                        isCurrentIntent = { currentMessage(it) && panel.route.isCurrent() },
                        onMessage = { id, request ->
                            if (currentMessage(request)) panel.route.openId(id)
                        },
                        onDismiss = onDismiss,
                        feedback = feedback,
                    )
                is SdkNativePanel.External ->
                    SdkExternalProfileSheet(owner, panel.author, panel.avatar, onDismiss)
                is SdkNativePanel.Members -> {
                    val metadata = rememberSdkServerMetadata(owner)
                    SdkMembersSheet(
                        owner,
                        metadata?.server?.name ?: ui(R.string.unknown),
                        onDismiss,
                    ) {
                        onProfile(owner, it, panel.route)
                    }
                }
                is SdkNativePanel.Options ->
                    when (val target = panel.target) {
                        is SdkConversationTarget.Channel ->
                            SdkChannelActionsSheet(owner, target.item, onDismiss)
                        is SdkConversationTarget.Direct ->
                            SdkDirectMessageOptions(owner, target.item, onDismiss, feedback)
                    }
            }
        }
    }
}
