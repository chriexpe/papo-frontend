package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.size
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** The original settings hierarchy, with each real page bound to the same admitted SDK owner. */
@Composable
internal fun SdkClientSettings(
    owner: SdkSessionOwner,
    client: FfiClient,
    server: FfiSavedServer,
    onBack: () -> Unit,
    onLogout: () -> Unit,
    feedback: (String) -> Unit,
) {
    val account = owner.account
    val scope = rememberSdkSurfaceScope(owner)
    val showFeedback by rememberUpdatedState(feedback)
    val metadata = rememberSdkServerMetadata(owner) { showFeedback(accountFailureMessage(it)) }
    val profiles = rememberSdkProfiles(owner)
    val profile = profiles.items.firstOrNull { it.member.id == account.userId }
    val serverName = metadata?.server?.name ?: server.address
    val name =
        displayName(profile?.member?.nickname, profile?.member?.username) ?: ui(R.string.unknown)
    DisposableEffect(owner, scope) {
        val load = scope.launch {
            if (owner.isRetiring) return@launch
            try {
                owner.session.loadProfiles(listOf(account.userId))
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                showFeedback(accountFailureMessage(failure))
            }
        }
        onDispose { load.cancel() }
    }
    LaunchedEffect(profiles.failure) {
        profiles.failure?.let { showFeedback(accountFailureMessage(it)) }
    }
    NativeClientSettings(
        server =
            AccountSettingsDisplay(
                me = account.userId,
                name = serverName,
                myName = name,
                username = profile?.member?.username.orEmpty(),
                hasBanner = profile?.bannerSource != null,
            ),
        serverKey = account.serverId,
        appearance = LocalClientPreferences.current.messageAppearance(account),
        avatar = { SdkUserAvatar(owner, account.userId, name, Modifier.size(44.dp)) },
        onBack = onBack,
        onLogout = onLogout,
        accountPage = { back, logout, notify ->
            SdkAccountSettings(owner, serverName, profile, back, logout, notify)
        },
        appearancePage = { SdkAppearanceSettings(owner, serverName) },
        notificationsPage = { SdkNotificationSettings(owner) },
        blockedPage = { SdkBlockedPeopleSettings(owner, serverName) },
        sessionsPage = { SdkSessionSettings(owner, serverName, it) },
        diagnosticsPage = { SdkDiagnosticSettings(owner, client, serverName, server.address, it) },
    )
}
