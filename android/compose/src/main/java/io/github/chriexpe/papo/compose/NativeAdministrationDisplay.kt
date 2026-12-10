package io.github.chriexpe.papo.compose

import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.*
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** Values consumed by the original native administration screens, with no domain owner. */
internal data class NativeAdministrationPageDisplay(
    val busy: Boolean,
    val loading: Boolean,
    val error: String,
    val canSubmit: Boolean = true,
)

internal data class NativeAdministrationChannelDisplay(
    val id: String,
    val name: String,
    val kind: String,
    val topic: String,
    val position: Long?,
    val parentId: String?,
)

internal data class NativeAdministrationRoleDisplay(
    val id: String,
    val name: String,
    val color: String = "",
    val permissions: NativeRolePermissionsDisplay? = null,
)

internal data class NativeAdministrationCapabilitiesDisplay(
    val manageServer: Boolean?,
    val manageChannels: Boolean?,
    val manageRoles: Boolean?,
    val manageWebhooks: Boolean?,
    val canBanMembers: Boolean?,
)

internal data class NativeAdministrationServerDisplay(
    val name: String,
    val serverPublic: Boolean?,
    val icon: @Composable (androidx.compose.ui.Modifier) -> Unit,
    val capabilities: NativeAdministrationCapabilitiesDisplay,
    val roles: List<NativeAdministrationRoleDisplay>,
    val summary: String,
    val channelSummary: String,
    val roleSummary: String,
    val stickerSummary: String,
)

internal data class NativeRolePermissionsDisplay(
    val manageServer: Boolean,
    val manageChannels: Boolean,
    val manageRoles: Boolean,
    val banMembers: Boolean,
    val pinMessage: Boolean,
    val everyoneMessage: Boolean,
    val sendAttachment: Boolean,
    val manageWebhooks: Boolean,
)

internal data class NativeAdministrationPersonDisplay(
    val id: String,
    val name: String,
    val username: String,
    val roles: List<String>,
    val banned: Boolean?,
    val owner: Boolean?,
    val canBan: Boolean,
)

internal data class NativeAdministrationStickerDisplay(val id: String, val name: String)

internal data class NativeAuditPartDisplay(val kind: String, val text: String)

internal data class NativeAuditEntryDisplay(
    val id: String?,
    val key: Any,
    val icon: NativeAuditIcon,
    val parts: List<NativeAuditPartDisplay>,
    val deletedText: String,
    val day: String,
    val time: String,
    val danger: Boolean,
)

/** Native icon choices, selected from an already interpreted shared audit deed. */
internal enum class NativeAuditIcon {
    MESSAGE,
    CHANNEL,
    ROLE,
    PERSON,
    STICKER,
    WEBHOOK,
    SERVER,
}

internal data class NativeWebhookDisplay(
    val id: String,
    val channelId: String,
    val name: String,
    val displayName: String,
)

internal data class NativeWebhookManagementDisplay(
    val hooks: List<NativeWebhookDisplay>,
    val busy: Boolean,
    val loading: Boolean,
    val loaded: Boolean,
    val error: String,
    val creationUnconfirmed: Boolean,
    val canSubmit: Boolean = true,
)

internal class NativeWebhookAvatarDisplay(
    val preview: @Composable (androidx.compose.ui.Modifier) -> Unit
)

internal class NativeWebhookTokenDisplay(val id: String, val name: String, val bytes: ByteArray)

internal data class NativeAuditPageDisplay(
    val rows: List<NativeAuditEntryDisplay>,
    val loading: Boolean,
    val error: String,
    val more: Boolean,
    val ready: Boolean,
)

internal data class NativeChannelAccessDisplay(
    val read: Boolean,
    val send: Boolean,
    val deleteMessages: Boolean,
    val connectVoice: Boolean,
)

internal data class NativeChannelRuleDisplay(
    val roleId: String,
    val roleName: String,
    val access: NativeChannelAccessDisplay,
)

/** Existing header/progress/error/snackbar state only; SDK forms retain all operation evidence. */
@Stable
internal class NativeAdministrationFeedback(
    val snackbar: SnackbarHostState,
    private val scope: CoroutineScope,
) {
    var busy by mutableStateOf(false)
    var loading by mutableStateOf(false)
    var error by mutableStateOf("")
    var refresh by mutableStateOf<(() -> Unit)?>(null)
    var leave by mutableStateOf<(() -> Unit)?>(null)

    fun saved(message: String) {
        scope.launch { snackbar.showSnackbar(message) }
    }
}

internal val LocalNativeAdministrationFeedback =
    staticCompositionLocalOf<NativeAdministrationFeedback> {
        error("Administration feedback requires its original settings sheet")
    }

/** Current shared page affordance; mutation authorization remains with the SDK/backend. */
internal val LocalSdkAdministrationCanSubmit = staticCompositionLocalOf { true }
