package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.papo.sdk.AndroidSdkClient
import com.papo.sdk.generated.FfiAvatarOwner
import com.papo.sdk.generated.FfiExternalAuthor

/** Concrete production destinations, preserving the original native hierarchy and overlays. */
@Composable
internal fun SdkApplicationGraph(
    sdk: AndroidSdkClient,
    intents: SdkLaunchIntents,
) {
    var panel by remember(sdk) { mutableStateOf<SdkNativePanel?>(null) }
    var failure by remember(sdk) { mutableStateOf("") }
    fun show(next: SdkNativePanel) {
        if (!next.route.isCurrent()) return
        intents.beginInteraction()
        panel = next
    }
    val profile: (SdkSessionOwner, String, SdkConversationRoute) -> Unit = { owner, id, route ->
        show(SdkNativePanel.Profile(owner, route, id))
    }
    val external:
        (SdkSessionOwner, SdkConversationRoute, FfiExternalAuthor, FfiAvatarOwner?) -> Unit =
        { owner, route, author, avatar ->
            show(SdkNativePanel.External(owner, route, author, avatar))
        }
    val options: (SdkSessionOwner, SdkConversationTarget, SdkConversationRoute) -> Unit =
        { owner, target, route ->
            show(SdkNativePanel.Options(owner, route, target))
        }
    val shown = panel?.takeIf { it.route.isCurrent() }
    LaunchedEffect(panel, shown) { if (shown == null) panel = null }
    val notification = intents.notification
    val recovery = intents.recovery
    CompositionLocalProvider(LocalMediaOverlayBlocking provides (shown != null)) {
        Box(Modifier.fillMaxSize()) {
            SdkAppShell(
                sdk = sdk,
                recoveryLink = recovery,
                onRecoveryHandled = { intents.handledRecovery(recovery) },
                notificationIntent = notification,
                onNotificationHandled = { intents.handledNotification(notification) },
                // Shared trigger aggregates are not the original global conversation/inbox totals.
                // Missing exact totals remain absent rather than a fabricated zero/count
                // conversion.
                directCount = null,
                notificationCount = null,
                slots =
                    SdkAppShellSlots(
                        lists =
                            SdkChannelListSlots(
                                search = { owner, lists, direct, open, modifier, route, defaultList
                                    ->
                                    SdkConversationSearch(
                                        owner,
                                        lists,
                                        direct,
                                        { target, opening ->
                                            if (route.isCurrent()) open(target, opening)
                                        },
                                        modifier,
                                        defaultList,
                                        onProfile = { profile(owner, it, route) },
                                        onExternal = { author, avatar ->
                                            external(owner, route, author, avatar)
                                        },
                                    )
                                },
                                serverInfo = { owner, server, metadata, canAdmin, settings, dismiss
                                    ->
                                    SdkServerInfoSheet(
                                        owner,
                                        server,
                                        metadata,
                                        canAdmin,
                                        settings,
                                        dismiss,
                                    )
                                },
                                serverSettings = { owner, server, dismiss ->
                                    SdkServerSettingsSheet(owner, server.address, dismiss)
                                },
                                serverImage = { session, metadata, name, modifier ->
                                    val original =
                                        LocalSdkSessionOwner.current?.takeIf {
                                            it.session === session
                                        }
                                    SdkServerIcon(original, metadata, name, modifier)
                                },
                                avatar = { owner, id, name, modifier, shape ->
                                    SdkUserAvatar(owner, id, name, modifier, shape)
                                },
                            ),
                        conversation = { owner, target, opening, handled, back, revealing, route ->
                            SdkConversationScreen(
                                owner,
                                target,
                                opening,
                                handled,
                                back,
                                revealing,
                                onMembers = { show(SdkNativePanel.Members(owner, route)) },
                                onProfile = { profile(owner, it, route) },
                                onExternal = { author, avatar ->
                                    external(owner, route, author, avatar)
                                },
                                covered = shown != null,
                            )
                        },
                        settings = { owner, server, back, logout ->
                            SdkClientSettings(owner, sdk.client, server, back, logout) {
                                if (!owner.isRetiring) failure = it
                            }
                        },
                        direct = { client, back, open, isCurrent ->
                            SdkGlobalDirectMessages(client, back, open, isCurrent, profile, options)
                        },
                        inbox = { client, back, open ->
                            SdkGlobalNotifications(client, back, open)
                        },
                        demo = { back, servers -> SdkExploreDemo(back, servers) },
                        profile = profile,
                        options = options,
                    ),
            )
            if (failure.isNotBlank())
                FeedbackPill(
                    failure,
                    { failure = "" },
                    Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(12.dp),
                )
        }
        shown?.let { original ->
            key(original) {
                SdkNativePanelContent(
                    original,
                    onDismiss = { if (panel === original) panel = null },
                    onProfile = profile,
                    beginMessage = intents::beginInteraction,
                    currentMessage = intents::isCurrentInteraction,
                    feedback = { if (original.route.isCurrent()) failure = it },
                )
            }
        }
    }
}
