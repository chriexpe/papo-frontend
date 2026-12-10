package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.generated.*

/** Original settings hierarchy, with one exact account owner and focused mounted SDK consumers. */
@Composable
internal fun SdkServerSettingsSheet(
    owner: SdkSessionOwner,
    serverAddress: String,
    onDismiss: () -> Unit,
) {
    var metadataError by remember(owner) { mutableStateOf("") }
    val metadata = rememberSdkServerMetadata(owner) { metadataError = accountFailureMessage(it) }
    var capabilityError by remember(owner) { mutableStateOf("") }
    val capabilities =
        rememberSdkAccountCapabilities(owner) { capabilityError = accountFailureMessage(it) }
    val grants = (capabilities?.server as? FfiServerCapabilitiesState.Available)?.value
    val mayDiscloseWebhook by rememberUpdatedState(grants?.manageWebhooks == true)
    val channels = rememberSdkAdministrationChannels(owner)
    val roles = rememberSdkRoles(owner)
    val catalog = if (grants?.manageServer == true) rememberSdkEmojiCatalog(owner) else null
    val stickerCount = remember(catalog?.value) { catalog?.value?.snapshot()?.emojis?.size }
    val server = metadata?.server
    val display =
        NativeAdministrationServerDisplay(
            name = server?.name ?: ui(R.string.server),
            serverPublic = server?.public,
            icon = { modifier ->
                SdkServerIcon(owner, server, server?.name ?: ui(R.string.server), modifier)
            },
            capabilities =
                NativeAdministrationCapabilitiesDisplay(
                    grants?.manageServer,
                    grants?.manageChannels,
                    grants?.manageRoles,
                    grants?.manageWebhooks,
                    grants?.banNonowner,
                ),
            roles =
                remember(roles.version, roles.available) {
                    roles.items.map {
                        NativeAdministrationRoleDisplay(
                            it.id,
                            it.name.orEmpty(),
                            it.color.orEmpty(),
                        )
                    }
                },
            summary =
                listOfNotNull(
                        server?.public?.let {
                            ui(
                                if (it) R.string.public_server_label
                                else R.string.private_server_label
                            )
                        },
                        server?.memberCount?.nativeCount()?.let(::administrationPeople),
                    )
                    .joinToString(" · "),
            channelSummary =
                server
                    ?.channelCount
                    ?.nativeCount()
                    ?.let { ui(R.string.label_1_s_channels_and_categories, it) }
                    .orEmpty(),
            roleSummary =
                server
                    ?.roleCount
                    ?.nativeCount()
                    ?.let { ui(R.string.roles_summary, uiQuantity(R.plurals.role_count, it)) }
                    .orEmpty(),
            stickerSummary =
                stickerCount?.let { uiQuantity(R.plurals.server_sticker_count, it) }.orEmpty(),
        )
    var token by remember(owner) { mutableStateOf<NativeWebhookTokenDisplay?>(null) }
    var mounted by remember(owner) { mutableStateOf(true) }
    fun dismissToken() {
        token?.bytes?.fill(0)
        token = null
    }
    DisposableEffect(owner) {
        onDispose {
            mounted = false
            dismissToken()
        }
    }
    LaunchedEffect(grants?.manageWebhooks) { if (grants?.manageWebhooks != true) dismissToken() }
    CompositionLocalProvider(LocalSdkSessionOwner provides owner) {
        NativeServerSettingsSheet(
            owner,
            grants?.manageWebhooks,
            onDismiss,
            page = { route, query, onQuery, dirty, saved, open ->
                val memberPage =
                    route == "People" ||
                        route == "Roles" ||
                        route == "New role" ||
                        route.startsWith("Role/") ||
                        route.startsWith("RolePeople/") ||
                        route == "Audit"
                val members = if (memberPage) rememberSdkMembers(owner) else null
                val people = members?.let { sdkAdministrationPeople(it, server, grants) }
                val rolePage = route == "Roles" || route == "New role" || route.startsWith("Role/")
                val definitions =
                    if (rolePage)
                        rememberSdkAdminPage(owner, "role-definitions") {
                            SdkRoleAdministrationState(owner)
                        }
                    else null
                val webhookPage =
                    route == "Webhooks" || route == "New webhook" || route.startsWith("Webhook/")
                val hooks =
                    if (webhookPage)
                        rememberSdkAdminPage(owner, "webhooks") {
                            SdkWebhookAdministrationState(owner)
                        }
                    else null
                val nativeChannels = channels.nativeItems
                val allowed =
                    when {
                        route == "Settings" -> true
                        route == "General" || route == "Stickers" || route == "Audit" ->
                            grants?.manageServer == true
                        route == "People" -> grants?.banNonowner == true
                        webhookPage -> grants?.manageWebhooks == true
                        rolePage || route.startsWith("RolePeople/") -> grants?.manageRoles == true
                        else -> grants?.manageChannels == true
                    }
                CompositionLocalProvider(LocalSdkAdministrationCanSubmit provides allowed) {
                    when {
                        route == "Settings" -> {
                            val refresh = rememberSdkServerGeneralRequests(owner)
                            val failure =
                                refresh.error.ifBlank {
                                    if (metadata == null && metadataError.isNotBlank())
                                        metadataError
                                    else if (capabilities == null) capabilityError
                                    else if (grants == null)
                                        ui(R.string.sdk_admin_permission_unavailable)
                                    else ""
                                }
                            sdkAdministrationStatus(
                                refresh.busy,
                                metadata == null && failure.isBlank(),
                                failure,
                                grants != null,
                                { refresh.notice },
                                refresh::consumeNotice,
                                refresh::refresh,
                            )
                            NativeServerSettingsOverview(
                                display,
                                nativeChannels,
                                query,
                                onQuery,
                                open,
                            )
                        }
                        route == "General" ->
                            SdkServerGeneral(
                                owner,
                                display,
                                server?.name != null && server.public != null,
                                dirty,
                                saved,
                            )
                        route == "Channels" -> SdkChannelAdministration(owner, channels, open)
                        route == "New channel" ||
                            route == "New category" ||
                            route.startsWith("Channel/") ->
                            SdkChannelEditor(
                                owner,
                                channels,
                                route.substringAfter('/', "").takeIf(String::isNotEmpty),
                                route == "New category",
                                dirty,
                                saved,
                                open,
                            )
                        route.startsWith("Access/") ->
                            SdkChannelAccess(owner, roles, route.substringAfter('/'))
                        route == "Roles" && definitions != null ->
                            SdkRoleAdministration(definitions, people, open)
                        (route == "New role" || route.startsWith("Role/")) && definitions != null ->
                            SdkRoleEditor(
                                definitions,
                                people,
                                route.substringAfter('/', "").takeIf(String::isNotEmpty),
                                dirty,
                                saved,
                                open,
                            )
                        route.startsWith("RolePeople/") ->
                            SdkRoleMembership(
                                owner,
                                roles,
                                people,
                                members?.failure,
                                route.substringAfter('/'),
                            )
                        route == "Webhooks" && hooks != null ->
                            SdkWebhookAdministration(owner, hooks, nativeChannels, open)
                        route == "New webhook" && hooks != null ->
                            SdkWebhookCreation(hooks, nativeChannels, dirty, saved) { created ->
                                if (mounted && !owner.isRetiring && mayDiscloseWebhook) {
                                    dismissToken()
                                    token = created
                                } else created.bytes.fill(0)
                            }
                        route.startsWith("Webhook/") && hooks != null ->
                            SdkWebhookIdentityEditor(
                                owner,
                                hooks,
                                route.substringAfter('/'),
                                dirty,
                                saved,
                            )
                        route == "People" ->
                            SdkPeopleAdministration(owner, people, members?.failure)
                        route == "Stickers" && catalog != null ->
                            SdkStickerAdministration(owner, catalog)
                        route == "Audit" && members != null ->
                            SdkAuditAdministration(owner, channels, members, roles)
                        else -> {
                            sdkAdministrationStatus(
                                false,
                                false,
                                ui(R.string.sdk_admin_permission_unavailable),
                                false,
                                { null },
                                {},
                                {},
                            )
                            AdministrationEmpty(ui(R.string.sdk_admin_permission_unavailable))
                        }
                    }
                }
            },
            token = { token?.let { NativeWebhookTokenDialog(serverAddress, it, ::dismissToken) } },
        )
    }
}

/** A platform quantity resource takes an Int; unavailable or unrepresentable counts stay absent. */
private fun Long.nativeCount(): Int? = takeIf { it in 0..Int.MAX_VALUE.toLong() }?.toInt()
