@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.papo.sdk.SecretBytes
import com.papo.sdk.generated.FfiPatchServerRequest
import com.papo.sdk.generated.FfiServerCapabilities
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** A server name's longest length, in characters (the backend's). */
private const val SERVER_NAME_MOST = 32

/** A server password's shortest length, in characters. */
private const val SERVER_PASSWORD_LEAST = 8

/** One page of server settings and whether the account may use it (desktop's `server_pages`). */
private enum class ServerPage(val allowed: (FfiServerCapabilities) -> Boolean) {
    Overview({ it.canAdmin || it.banNonowner }),
    General({ it.manageServer }),
    Channels({ it.manageChannels }),
    Channel({ it.manageChannels }),
    ChannelAccess({ it.manageChannels }),
    Roles({ it.manageRoles }),
    Role({ it.manageRoles }),
    RolePeople({ it.manageRoles }),
    People({ it.banNonowner }),
    Stickers({ it.manageServer }),
    Webhooks({ it.manageWebhooks }),
    Webhook({ it.manageWebhooks }),
    Audit({ it.manageServer }),
}

/** A page's route: its name, then its subject's id after a slash when it has one. */
private fun route(page: ServerPage, id: String = "") =
    if (id.isEmpty()) page.name else "${page.name}/$id"

private fun pageOf(route: String) = ServerPage.valueOf(route.substringBefore('/'))

/**
 * One account call at a time from server settings: the header's spinner while it runs, the page's
 * failure line when it fails, a note at the bottom when it is done. The SDK authorizes and applies
 * every change; nothing here mirrors the server.
 */
@Stable
internal class AdminCalls(
    private val coroutines: kotlinx.coroutines.CoroutineScope,
    private val snackbar: SnackbarHostState,
) {
    var busy by mutableStateOf(false)
        private set

    var error by mutableStateOf("")

    /** Shows [message] at the bottom, for a change made outside [run] (a picture's editor). */
    fun note(message: String) {
        coroutines.launch { snackbar.showSnackbar(message) }
    }

    /** Runs [request]; on success [done] runs and [message] shows. Never repeated on failure. */
    fun run(message: String, done: () -> Unit = {}, request: suspend () -> Unit) {
        if (busy) return
        busy = true
        error = ""
        coroutines.launch {
            try {
                request()
                done()
                snackbar.showSnackbar(message)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                // An uncertain answer is not repeated: the next read shows what the server holds.
                error = ui(R.string.couldn_t_save_changes)
            } finally {
                busy = false
            }
        }
    }
}

/**
 * Server settings, in the established full-screen layout: an overview with the pages the account
 * may use (desktop's capability rules), and a page stack with Back. A page's facts come from the
 * account's SDK observations; its changes go through the SDK's operations. While capabilities are
 * unknown (a reconnect) the last known ones hold; a page the account may no longer use closes.
 */
@Composable
internal fun ServerSettings(
    scope: AccountScope,
    identity: ServerIdentity,
    address: String,
    onDismiss: () -> Unit,
) {
    val coroutines = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    val calls = remember(scope) { AdminCalls(coroutines, snackbar) }
    val roleDefinitions = remember(scope) { RoleDefinitions(scope) }
    val webhooks = remember(scope) { ServerWebhookList(scope) }
    var pages by
        rememberSaveable(scope.account) { mutableStateOf(listOf(ServerPage.Overview.name)) }
    var dirtyPages by rememberSaveable(scope.account) { mutableStateOf(emptyList<String>()) }
    var discard by remember { mutableStateOf(false) }
    var known by remember(scope) { mutableStateOf(scope.serverCapabilities) }
    scope.serverCapabilities?.let { known = it }
    val can = known
    val holder = rememberSaveableStateHolder()
    val route = pages.last()
    val page = pageOf(route)
    val subject = route.substringAfter('/', "")
    fun pop() {
        holder.removeState(route)
        dirtyPages = dirtyPages - route
        if (pages.size > 1) pages = pages.dropLast(1) else onDismiss()
    }
    fun back() {
        if (calls.busy) return
        if (route in dirtyPages) discard = true else pop()
    }
    fun open(next: ServerPage, id: String = "") {
        pages = pages + route(next, id)
    }
    val dirty: (Boolean) -> Unit = { value ->
        dirtyPages = if (value) (dirtyPages + route).distinct() else dirtyPages - route
    }
    // A page the account may no longer use closes, and with none left the panel does.
    LaunchedEffect(can, route) {
        if (can == null) return@LaunchedEffect
        if (!ServerPage.Overview.allowed(can)) onDismiss()
        else if (!page.allowed(can)) pages = pages.filter { pageOf(it).allowed(can) }
    }
    Dialog(
        onDismissRequest = ::back,
        properties =
            DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        val haze = remember { HazeState() }
        CompositionLocalProvider(LocalHaze provides haze, LocalAccountScope provides scope) {
            Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                Box(
                    Modifier.fillMaxSize()
                        .navigationBarsPadding()
                        .imePadding()
                        .testTag("server-settings")
                ) {
                    Column(Modifier.fillMaxSize()) {
                        SettingsHeader(
                            when (page) {
                                ServerPage.Overview -> ui(R.string.server_settings)
                                ServerPage.Channel ->
                                    if (subject == NEW_CHANNEL) ui(R.string.create_channel)
                                    else if (subject == NEW_CATEGORY) ui(R.string.create_category)
                                    else ui(R.string.edit_channel)
                                ServerPage.ChannelAccess -> ui(R.string.channel_access)
                                ServerPage.Role ->
                                    if (subject == NEW_ROLE) ui(R.string.create_role)
                                    else ui(R.string.edit_role)
                                ServerPage.RolePeople -> ui(R.string.role_members)
                                ServerPage.Webhooks -> ui(R.string.webhooks)
                                ServerPage.Webhook ->
                                    if (subject == NEW_WEBHOOK) ui(R.string.create_webhook)
                                    else ui(R.string.webhook_edit_identity)
                                else -> uiLabel(page.name)
                            },
                            ::back,
                            close = page == ServerPage.Overview,
                            enabled = !calls.busy,
                        ) {
                            if (calls.busy)
                                CircularProgressIndicator(
                                    Modifier.padding(12.dp).size(24.dp),
                                    strokeWidth = 2.dp,
                                )
                        }
                        if (calls.error.isNotBlank()) SettingsError(calls.error)
                        holder.SaveableStateProvider(route) {
                            when (page) {
                                ServerPage.Overview ->
                                    ServerSettingsOverview(scope, identity, can, ::open)
                                ServerPage.General ->
                                    GeneralServerSettings(scope, identity, calls, dirty, ::pop)
                                ServerPage.Channels ->
                                    ServerChannelList(scope, calls) { open(ServerPage.Channel, it) }
                                ServerPage.Channel ->
                                    ServerChannelEditor(scope, calls, subject, dirty, ::pop) {
                                        open(ServerPage.ChannelAccess, it)
                                    }
                                ServerPage.ChannelAccess ->
                                    ServerChannelAccess(scope, calls, subject)
                                ServerPage.Roles ->
                                    ServerRoleList(scope, calls) { open(ServerPage.Role, it) }
                                ServerPage.Role ->
                                    ServerRoleEditor(
                                        scope,
                                        calls,
                                        roleDefinitions,
                                        subject,
                                        dirty,
                                        ::pop,
                                    ) {
                                        open(ServerPage.RolePeople, it)
                                    }
                                ServerPage.RolePeople -> ServerRolePeople(scope, calls, subject)
                                ServerPage.People -> ServerPeople(scope, calls)
                                ServerPage.Stickers -> ServerStickers(scope, calls)
                                ServerPage.Audit -> ServerAudit(scope)
                                ServerPage.Webhooks ->
                                    ServerWebhooks(scope, calls, webhooks) {
                                        open(ServerPage.Webhook, it)
                                    }
                                ServerPage.Webhook ->
                                    if (subject == NEW_WEBHOOK)
                                        NewServerWebhook(scope, calls, webhooks, dirty, ::pop)
                                    else
                                        ServerWebhookIdentity(
                                            scope,
                                            calls,
                                            webhooks,
                                            subject,
                                            dirty,
                                            ::pop,
                                        )
                            }
                        }
                    }
                    SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).padding(12.dp))
                }
                webhooks.issued?.let { created ->
                    WebhookTokenDialog(address, created) { webhooks.issued = null }
                }
                if (discard)
                    AlertDialog(
                        onDismissRequest = { discard = false },
                        title = { Text(ui(R.string.discard_changes)) },
                        text = { Text(ui(R.string.your_unsaved_edits_will_be_lost)) },
                        confirmButton = {
                            TextButton(
                                onClick = {
                                    discard = false
                                    pop()
                                }
                            ) {
                                Text(ui(R.string.discard))
                            }
                        },
                        dismissButton = {
                            TextButton(onClick = { discard = false }) {
                                Text(ui(R.string.keep_editing))
                            }
                        },
                    )
            }
        }
    }
}

@Composable
private fun ServerSettingsOverview(
    scope: AccountScope,
    identity: ServerIdentity,
    can: FfiServerCapabilities?,
    open: (ServerPage) -> Unit,
) {
    val server = scope.metadata?.server
    val people = server?.memberCount?.toInt() ?: scope.members.everyone.size
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("server-settings-overview"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item {
            SettingsCard {
                Row(
                    Modifier.fillMaxWidth().padding(16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    ServerIcon(identity.name, identity.icon)
                    Column {
                        Text(identity.name, style = MaterialTheme.typography.titleMedium)
                        Text(
                            "${if (server?.public != false) ui(R.string.public_server_label) else ui(R.string.private_server_label)} · ${administrationPeople(people)}",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }
        if (can != null && ServerPage.General.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("General"),
                        ui(R.string.name_picture_and_server_access),
                        Icons.Outlined.Settings,
                        { open(ServerPage.General) },
                    )
                }
            }
        if (can != null && ServerPage.Channels.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("Channels"),
                        ui(
                            R.string.label_1_s_channels_and_categories,
                            scope.channels.rows.items.size,
                        ),
                        Icons.Outlined.Tag,
                        { open(ServerPage.Channels) },
                    )
                }
            }
        if (can != null && ServerPage.Roles.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("Roles"),
                        ui(
                            R.string.roles_summary,
                            uiQuantity(R.plurals.role_count, scope.roles.size),
                        ),
                        Icons.Outlined.Badge,
                        { open(ServerPage.Roles) },
                    )
                }
            }
        if (can != null && ServerPage.People.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("People"),
                        ui(R.string.server_access_and_moderation),
                        Icons.Outlined.PeopleOutline,
                        { open(ServerPage.People) },
                    )
                }
            }
        if (can != null && ServerPage.Stickers.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("Stickers"),
                        uiQuantity(R.plurals.server_sticker_count, scope.emojis.size),
                        Icons.Outlined.EmojiEmotions,
                        { open(ServerPage.Stickers) },
                    )
                }
            }
        if (can != null && ServerPage.Webhooks.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        ui(R.string.webhooks),
                        ui(R.string.webhooks_summary),
                        Icons.Outlined.Webhook,
                        { open(ServerPage.Webhooks) },
                    )
                }
            }
        if (can != null && ServerPage.Audit.allowed(can))
            item {
                SettingsCard {
                    SettingsLink(
                        uiLabel("Audit"),
                        ui(R.string.who_changed_what),
                        Icons.Outlined.History,
                        { open(ServerPage.Audit) },
                    )
                }
            }
    }
}

/**
 * The server's name, picture and access. Only what changed is sent (`patchServer`), so a new name
 * never touches the picture, access or password; the picture is cut and uploaded by the SDK.
 */
@Composable
private fun GeneralServerSettings(
    scope: AccountScope,
    identity: ServerIdentity,
    calls: AdminCalls,
    onDirty: (Boolean) -> Unit,
    onSaved: () -> Unit,
) {
    val server = scope.metadata?.server
    val savedName = server?.name ?: identity.name
    val savedPublic = server?.public != false
    var name by rememberSaveable { mutableStateOf(savedName) }
    var public by rememberSaveable { mutableStateOf(savedPublic) }
    // A password lives only in this composition, never in saved state.
    var password by remember { mutableStateOf("") }
    var picture by remember { mutableStateOf<EditorPicture?>(null) }
    val context = LocalContext.current
    val coroutines = rememberCoroutineScope()
    val picker =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri == null) return@rememberLauncherForActivityResult
            coroutines.launch {
                try {
                    picture = scope.stagePicture(context, uri)
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (_: AnimatedPictureException) {
                    calls.error = ui(R.string.picture_animated_unsupported)
                } catch (_: Exception) {
                    calls.error = ui(R.string.couldn_t_open_this_picture)
                }
            }
        }
    val trimmed = name.trim()
    val dirty = trimmed != savedName || public != savedPublic || password.isNotEmpty()
    SideEffect { onDirty(dirty) }
    val nameValid =
        trimmed.isNotEmpty() && trimmed.codePointCount(0, trimmed.length) <= SERVER_NAME_MOST
    // Going private needs a password; a new one must be long enough.
    val passwordInvalid =
        (!public && savedPublic || password.isNotEmpty()) &&
            password.codePointCount(0, password.length) < SERVER_PASSWORD_LEAST
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("server-general-settings"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item {
            SettingsCard {
                SettingsLink(
                    ui(R.string.server_picture),
                    ui(R.string.crop_and_preview_before_saving),
                    Icons.Outlined.AddPhotoAlternate,
                    {
                        picker.launch(arrayOf("image/png", "image/jpeg", "image/gif", "image/webp"))
                    },
                    leading = { ServerIcon(identity.name, identity.icon, Modifier.size(64.dp)) },
                    target = "server-icon",
                )
            }
        }
        item {
            OutlinedTextField(
                name,
                { name = it },
                Modifier.fillMaxWidth()
                    .then(settingTarget("server-name"))
                    .testTag("server-name-field"),
                label = { Text(ui(R.string.server_name)) },
                singleLine = true,
                enabled = !calls.busy,
                isError = !nameValid,
            )
        }
        item {
            SettingsCard {
                Column(Modifier.padding(horizontal = 16.dp).then(settingTarget("server-access"))) {
                    AdministrationToggle(ui(R.string.public_server), public, !calls.busy) {
                        public = it
                    }
                    Text(
                        ui(R.string.private_servers_require_a_server_password),
                        Modifier.padding(bottom = 16.dp),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
        if (!public)
            item {
                OutlinedTextField(
                    password,
                    { password = it },
                    Modifier.fillMaxWidth().then(settingTarget("server-password")),
                    singleLine = true,
                    enabled = !calls.busy,
                    visualTransformation = PasswordVisualTransformation(),
                    label = {
                        Text(
                            if (savedPublic) ui(R.string.server_password)
                            else ui(R.string.new_password_optional)
                        )
                    },
                    isError = passwordInvalid,
                    supportingText = {
                        Text(
                            if (passwordInvalid) ui(R.string.use_at_least_eight_characters)
                            else ui(R.string.leave_empty_to_keep_the_current_password)
                        )
                    },
                )
            }
        item {
            Button(
                enabled = dirty && nameValid && !passwordInvalid && !calls.busy,
                onClick = {
                    val request =
                        FfiPatchServerRequest(
                            name = trimmed.takeIf { it != savedName },
                            iconBlob = null,
                            iconFormat = null,
                            password =
                                password
                                    .takeIf { it.isNotEmpty() }
                                    ?.let {
                                        SecretBytes(it.toByteArray())
                                    },
                            public = public.takeIf { it != savedPublic },
                        )
                    calls.run(
                        ui(R.string.server_saved),
                        done = {
                            password = ""
                            onSaved()
                        },
                    ) {
                        scope.session.operations().patchServer(request)
                    }
                },
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
            ) {
                Text(ui(R.string.save_server))
            }
        }
    }
    picture?.let { chosen ->
        ImageEditor(
            chosen,
            ImageUse.ServerImage,
            onDismiss = {
                picture = null
                chosen.staged.release()
            },
        ) { crop ->
            scope.session.operations().updateServerImage(chosen.staged, 0u, crop)
            calls.note(ui(R.string.server_picture_updated))
        }
    }
}
