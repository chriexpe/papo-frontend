package io.github.chriexpe.papo.compose

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.Color
import com.papo.sdk.connectionStates
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** One requested profile, observed from the original shared owner rather than a roster mirror. */
@Composable
internal fun SdkProfileSheet(
    owner: SdkSessionOwner,
    id: String,
    onMessageRequested: () -> Long,
    isCurrentIntent: (Long) -> Boolean,
    onMessage: (String, Long) -> Unit,
    onDismiss: () -> Unit,
    feedback: (String) -> Unit,
) {
    val profiles = rememberSdkProfiles(owner)
    val members = rememberSdkMembers(owner)
    val blocks = rememberSdkBlocks(owner)
    val profile = profiles.items.firstOrNull { it.member.id == id }
    val member = profile?.member ?: members.items.firstOrNull { it.id == id }
    val activity = rememberSdkPersonActivity(owner, id)
    val capabilities = rememberSdkAccountCapabilities(owner)
    val serverCapabilities = (capabilities?.server as? FfiServerCapabilitiesState.Available)?.value
    val connection = rememberSdkProfileConnection(owner)
    val action = rememberSdkSocialRequest(owner, "direct/$id")
    val name = displayName(member?.nickname, member?.username) ?: id
    val showFeedback by rememberUpdatedState(feedback)
    LaunchedEffect(action) {
        // A reopened sheet retains the original unknown outcome without resubmitting it.
        if (action.unknown && action.error.isNotBlank()) showFeedback(action.error)
    }
    val display =
        NativeProfileDisplay(
            account = owner,
            me = owner.session.account().userId,
            person =
                member?.let {
                    NativeProfilePerson(
                        name,
                        it.username.orEmpty(),
                        sdkPresenceLabel(activity?.presence),
                    )
                },
            profile =
                member?.let {
                    NativeProfileDetails(
                        loaded = profile != null,
                        statusMessage = activity?.statusPhrase ?: profile?.statusMessage.orEmpty(),
                        description = profile?.description.orEmpty(),
                        createdAt = profile?.memberSince.orEmpty(),
                        roles =
                            profile?.member?.roles.orEmpty().map { role ->
                                NativeProfileRole(role.name.orEmpty(), role.color.orEmpty())
                            },
                    )
                },
            blocked = if (blocks.available) blocks.items.any { it.id == id } else null,
            connection =
                when (connection) {
                    FfiConnectionState.Online -> "online"
                    null -> "unknown"
                    else -> "offline"
                },
            canResetPasswords = serverCapabilities?.resetOtherPassword == true,
        )
    NativeUserProfileSheet(
        server = display,
        id = id,
        onDismiss = onDismiss,
        onMessage = { user ->
            if (!action.busy && !action.unknown) {
                val request = onMessageRequested()
                action.submit(
                    report = { if (isCurrentIntent(request)) showFeedback(it) },
                    currentResult = { value ->
                        if (isCurrentIntent(request)) {
                            val direct = value as? FfiOperationValue.Direct
                            if (direct != null) onMessage(direct.value.id, request)
                        }
                    },
                ) {
                    it.openDirectConversation(user)
                }
                onDismiss()
            }
        },
        onLoad = {
            owner.coroutineScope.launch {
                try {
                    owner.session.loadProfiles(listOf(id))
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    showFeedback(accountFailureMessage(failure))
                }
            }
        },
        nameColor = sdkNameColor(member, MaterialTheme.colorScheme.onSurface),
        avatar = { SdkUserAvatar(owner, id, name, it) },
        banner = { SdkProfileBanner(owner, profile?.bannerSource, it) },
        blockPerson = { dismiss ->
            display.blocked?.let {
                SdkBlockPersonDialog(owner, id, name, it, dismiss, showFeedback)
            }
        },
        recoveryLink = { dismiss ->
            SdkGenerateRecoveryLink(owner, id, name, dismiss)
        },
        canMessage = !action.busy && !action.unknown,
    )
}

internal fun sdkNameColor(member: FfiMemberItem?, fallback: Color): Color =
    member?.nameColour?.let { Color(it.red.toInt(), it.green.toInt(), it.blue.toInt()) } ?: fallback

internal fun sdkPresenceLabel(presence: FfiPresenceMark?): String =
    when (presence) {
        FfiPresenceMark.AVAILABLE -> "online"
        FfiPresenceMark.AWAY -> "away"
        FfiPresenceMark.BUSY -> "busy"
        FfiPresenceMark.OFFLINE -> "offline"
        else -> "unknown"
    }

@Composable
internal fun rememberSdkProfileConnection(owner: SdkSessionOwner): FfiConnectionState? {
    var current by remember(owner) { mutableStateOf<FfiConnectionState?>(null) }
    val source = remember(owner) { owner.session.connectionStates() }
    SdkSessionObservation(owner, source, { current = null }) { current = it.state }
    return current
}
