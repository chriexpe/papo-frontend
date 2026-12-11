@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiPresenceMark
import com.papo.sdk.generated.FfiProfileChange
import com.papo.sdk.generated.FfiUpdateBannerRequest
import com.papo.sdk.generated.FfiUpdateStatusRequest
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** The account's profile as last confirmed: what the page edits from. */
private data class OwnProfile(
    val nickname: String,
    val username: String,
    val statusMessage: String,
    val description: String,
    val typing: String,
)

/**
 * The account's own page: its profile text (nickname, status, about, typing phrase) saved through
 * the SDK's `changeProfile` (only the fields changed, merged over what the server holds), presence
 * through `updateStatus`, the photo and banner framed in the image editor and cut by the SDK,
 * Change password through the account's auth, and Sign out. Like desktop, a row shows the confirmed
 * value: nothing is optimistic, and a failure keeps the old value.
 */
@Composable
internal fun AccountSettings(
    scope: AccountScope,
    serverName: String,
    onBack: () -> Unit,
    onLogout: () -> Unit,
    feedback: (String) -> Unit,
) {
    val coroutines = rememberCoroutineScope()
    val me = scope.account.userId
    // The backend replaces the text fields together, so they are editable only once read back.
    val loaded =
        scope.profile(me)?.let { profile ->
            OwnProfile(
                nickname = profile.member.nickname.orEmpty(),
                username = profile.member.username.orEmpty(),
                statusMessage = profile.statusMessage.orEmpty(),
                description = profile.description.orEmpty(),
                typing = profile.typingPhrase.orEmpty(),
            )
        }
    val presence = scope.presence(me)
    LaunchedEffect(scope.account) { scope.loadProfile(me) }
    var error by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    // Null means untouched: refreshed server values must not overwrite an in-progress draft.
    var nickname by rememberSaveable(scope.account) { mutableStateOf<String?>(null) }
    var status by rememberSaveable(scope.account) { mutableStateOf<String?>(null) }
    var about by rememberSaveable(scope.account) { mutableStateOf<String?>(null) }
    var typing by rememberSaveable(scope.account) { mutableStateOf<String?>(null) }
    var discard by remember { mutableStateOf(false) }
    var logout by remember { mutableStateOf(false) }
    var passwordDialog by remember { mutableStateOf(false) }
    // Credentials live only in this composition, never in saved instance state or preferences.
    var password by remember { mutableStateOf("") }
    var repeatPassword by remember { mutableStateOf("") }
    val target = LocalSettingTarget.current
    val list = rememberLazyListState()
    LaunchedEffect(target, loaded != null, error) {
        // The preview and the picture buttons come first.
        val base = 2 + (if (loaded == null) 1 else 0) + (if (error.isNotBlank()) 1 else 0)
        val index =
            when (target) {
                "nickname" -> base + 1
                "status" -> base + 2
                "about" -> base + 3
                "presence" -> base + 5
                "typing" -> base + 7
                "password",
                "logout" -> base + 10
                else -> -1
            }
        if (index >= 0 && loaded != null) list.scrollToItem(index)
    }
    val dirty =
        loaded?.let {
            nickname != null && nickname != it.nickname ||
                status != null && status != it.statusMessage ||
                about != null && about != it.description ||
                typing != null && typing != it.typing
        } ?: false
    val back: () -> Unit = {
        if (!busy) {
            if (dirty) discard = true else onBack()
        }
    }
    BackHandler { back() }
    /** Runs one account call at a time; [done] runs only after it succeeded. */
    fun call(message: String, failure: Int, done: () -> Unit = {}, request: suspend () -> Unit) {
        if (busy) return
        busy = true
        error = ""
        coroutines.launch {
            try {
                request()
                done()
                feedback(message)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                error = ui(failure)
            } finally {
                busy = false
            }
        }
    }
    fun saveProfile(saved: OwnProfile) {
        // Only what changed goes; the SDK merges it over what the server holds.
        val change =
            FfiProfileChange(
                nickname = nickname?.takeIf { it != saved.nickname },
                statusMessage = status?.takeIf { it != saved.statusMessage },
                description = about?.takeIf { it != saved.description },
                typing = typing?.takeIf { it != saved.typing },
            )
        call(
            ui(R.string.profile_saved),
            R.string.couldn_t_save_changes,
            done = {
                nickname = null
                status = null
                about = null
                typing = null
            },
        ) {
            scope.session.operations().changeProfile(change)
        }
    }
    val context = LocalContext.current
    var pictureUse by remember { mutableStateOf(ImageUse.Avatar) }
    var picture by remember { mutableStateOf<EditorPicture?>(null) }
    val picker =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri == null || busy) return@rememberLauncherForActivityResult
            busy = true
            error = ""
            coroutines.launch {
                try {
                    picture = scope.stagePicture(context, uri)
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (_: AnimatedPictureException) {
                    error = ui(R.string.picture_animated_unsupported)
                } catch (_: Exception) {
                    error = ui(R.string.couldn_t_open_this_image)
                } finally {
                    busy = false
                }
            }
        }
    picture?.let { chosen ->
        val use = pictureUse
        ImageEditor(
            chosen,
            use,
            onDismiss = {
                picture = null
                chosen.staged.release()
            },
        ) { crop ->
            val operations = scope.session.operations()
            if (use == ImageUse.Banner) operations.updateBannerFromImage(chosen.staged, 0u, crop)
            else operations.updateAvatarFromImage(chosen.staged, 0u, crop)
            scope.loadProfile(me)
            feedback(
                if (use == ImageUse.Banner) ui(R.string.profile_banner_updated)
                else ui(R.string.profile_photo_updated)
            )
        }
    }
    fun pick(use: ImageUse) {
        pictureUse = use
        picker.launch(arrayOf("image/png", "image/jpeg", "image/gif", "image/webp"))
    }
    Column(Modifier.fillMaxSize()) {
        SettingsHeader(uiLabel("Account"), back) {
            if (busy)
                CircularProgressIndicator(Modifier.padding(12.dp).size(24.dp), strokeWidth = 2.dp)
            else
                FilledTonalButton(
                    enabled = dirty && loaded != null,
                    onClick = { loaded?.let(::saveProfile) },
                    modifier = Modifier.testTag("save-account"),
                ) {
                    Text(ui(R.string.save))
                }
        }
        LazyColumn(
            Modifier.fillMaxSize()
                .imePadding()
                .hazeSource(LocalHaze.current)
                .testTag("account-settings"),
            state = list,
            contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 40.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            item {
                AccountProfilePreview(
                    scope,
                    displayName =
                        nickname?.ifBlank { null }
                            ?: loaded?.nickname?.ifBlank { null }
                            ?: scope.memberName(me).orEmpty(),
                    username = loaded?.username ?: scope.member(me)?.username.orEmpty(),
                    statusMessage = status ?: loaded?.statusMessage.orEmpty(),
                )
            }
            item {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(
                        modifier = Modifier.then(settingTarget("avatar")),
                        enabled = !busy && loaded != null,
                        onClick = { pick(ImageUse.Avatar) },
                    ) {
                        Text(ui(R.string.change_photo))
                    }
                    OutlinedButton(
                        modifier = Modifier.then(settingTarget("banner")),
                        enabled = !busy && loaded != null,
                        onClick = { pick(ImageUse.Banner) },
                    ) {
                        Text(ui(R.string.change_banner))
                    }
                    if (scope.profile(me)?.bannerMedia != null)
                        TextButton(
                            modifier = Modifier.then(settingTarget("remove-banner")),
                            enabled = !busy,
                            onClick = {
                                call(ui(R.string.banner_removed), R.string.couldn_t_save_changes) {
                                    scope.session
                                        .operations()
                                        .updateBanner(FfiUpdateBannerRequest("", ""))
                                    scope.loadProfile(me)
                                }
                            },
                        ) {
                            Text(ui(R.string.remove_banner))
                        }
                }
            }
            if (loaded == null)
                item {
                    LinearProgressIndicator(
                        Modifier.fillMaxWidth().semantics {
                            contentDescription = ui(R.string.loading_account)
                        }
                    )
                }
            if (error.isNotBlank()) item { SettingsError(error) }
            if (loaded != null) {
                item { SettingsLabel(ui(R.string.profile_on_1_s, serverName)) }
                item {
                    OutlinedTextField(
                        nickname ?: loaded.nickname,
                        { nickname = it },
                        Modifier.fillMaxWidth()
                            .then(settingTarget("nickname"))
                            .testTag("account-nickname"),
                        label = { Text(ui(R.string.display_name)) },
                        singleLine = true,
                        enabled = !busy,
                    )
                }
                item {
                    OutlinedTextField(
                        status ?: loaded.statusMessage,
                        { status = it },
                        Modifier.fillMaxWidth()
                            .then(settingTarget("status"))
                            .testTag("account-status"),
                        label = { Text(ui(R.string.status_message)) },
                        maxLines = 3,
                        enabled = !busy,
                    )
                }
                item {
                    OutlinedTextField(
                        about ?: loaded.description,
                        { about = it },
                        Modifier.fillMaxWidth()
                            .then(settingTarget("about"))
                            .testTag("account-about"),
                        label = { Text(ui(R.string.about_you)) },
                        minLines = 3,
                        maxLines = 6,
                        enabled = !busy,
                    )
                }
                item { SettingsLabel(ui(R.string.presence)) }
                item {
                    AccountPresence(presence, busy) { value ->
                        call(ui(R.string.presence_updated), R.string.couldn_t_save_changes) {
                            scope.session
                                .operations()
                                .updateStatus(FfiUpdateStatusRequest(value.wire()))
                        }
                    }
                }
                item { SettingsLabel(ui(R.string.when_you_type)) }
                item {
                    OutlinedTextField(
                        typing ?: loaded.typing,
                        { typing = it },
                        Modifier.fillMaxWidth()
                            .then(settingTarget("typing"))
                            .testTag("account-typing"),
                        label = { Text(ui(R.string.typing_phrase)) },
                        supportingText = {
                            Text(ui(R.string.leave_empty_to_use_the_default_phrase))
                        },
                        singleLine = true,
                        enabled = !busy,
                    )
                }
                item {
                    SettingsCard {
                        val name = nickname?.ifBlank { null } ?: loaded.nickname
                        val phrase = (typing ?: loaded.typing).ifBlank { ui(R.string.is_typing) }
                        Text(
                            "•••  $name $phrase",
                            Modifier.padding(16.dp),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
            item { SettingsLabel(ui(R.string.security)) }
            item {
                SettingsCard {
                    SettingsLink(
                        ui(R.string.change_password),
                        ui(R.string.choose_a_new_password_for_this_server),
                        Icons.Outlined.Lock,
                        { if (!busy) passwordDialog = true },
                        target = "password",
                    )
                    SettingsDivider()
                    SettingsLink(
                        ui(R.string.sign_out),
                        ui(R.string.end_this_account_s_session_on_1_s, serverName),
                        Icons.Outlined.Logout,
                        { if (!busy) logout = true },
                        target = "logout",
                    )
                }
            }
        }
    }
    if (discard)
        AlertDialog(
            onDismissRequest = { discard = false },
            title = { Text(ui(R.string.discard_profile_changes)) },
            text = { Text(ui(R.string.your_unsaved_edits_will_be_lost)) },
            confirmButton = {
                TextButton(
                    onClick = {
                        discard = false
                        onBack()
                    }
                ) {
                    Text(ui(R.string.discard))
                }
            },
            dismissButton = {
                TextButton(onClick = { discard = false }) { Text(ui(R.string.keep_editing)) }
            },
        )
    if (logout)
        AlertDialog(
            onDismissRequest = { logout = false },
            title = { Text(ui(R.string.sign_out_2)) },
            text = { Text(ui(R.string.you_ll_need_to_sign_in_again_on_1_s, serverName)) },
            confirmButton = {
                TextButton(
                    onClick = {
                        logout = false
                        onLogout()
                    }
                ) {
                    Text(ui(R.string.sign_out))
                }
            },
            dismissButton = {
                TextButton(onClick = { logout = false }) { Text(ui(R.string.cancel)) }
            },
        )
    if (passwordDialog) {
        val closePassword = {
            passwordDialog = false
            password = ""
            repeatPassword = ""
        }
        AlertDialog(
            onDismissRequest = { if (!busy) closePassword() },
            title = { Text(ui(R.string.change_password)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(ui(R.string.change_password_description, serverName))
                    OutlinedTextField(
                        password,
                        { password = it },
                        label = { Text(ui(R.string.new_password)) },
                        singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                        enabled = !busy,
                    )
                    OutlinedTextField(
                        repeatPassword,
                        { repeatPassword = it },
                        label = { Text(ui(R.string.repeat_password)) },
                        singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                        enabled = !busy,
                    )
                    if (error.isNotBlank()) Text(error, color = MaterialTheme.colorScheme.error)
                }
            },
            confirmButton = {
                TextButton(
                    enabled =
                        !busy &&
                            password.codePointCount(0, password.length) >= 8 &&
                            password == repeatPassword,
                    onClick = {
                        val chosen = password
                        call(
                            ui(R.string.password_changed),
                            R.string.couldn_t_save_changes,
                            done = closePassword,
                        ) {
                            scope.session.auth().changePassword(chosen)
                        }
                    },
                ) {
                    Text(if (busy) ui(R.string.changing) else ui(R.string.change_password))
                }
            },
            dismissButton = {
                TextButton(enabled = !busy, onClick = closePassword) { Text(ui(R.string.cancel)) }
            },
        )
    }
}

@Composable
private fun AccountProfilePreview(
    scope: AccountScope,
    displayName: String,
    username: String,
    statusMessage: String,
) {
    val me = scope.account.userId
    SettingsCard {
        Box(Modifier.fillMaxWidth()) {
            PersonBanner(
                scope,
                scope.profile(me)?.bannerMedia,
                Modifier.fillMaxWidth().height(120.dp),
            )
            UserAvatar(
                me,
                displayName,
                Modifier.padding(start = 20.dp, top = 84.dp).size(80.dp),
            )
        }
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                displayName,
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
            )
            Text("@$username", color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (statusMessage.isNotBlank())
                Text(
                    statusMessage,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 3,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                )
        }
    }
}

/** The status the backend takes for a presence: none for available (its default). */
private fun FfiPresenceMark.wire(): String? =
    when (this) {
        FfiPresenceMark.AWAY -> "away"
        FfiPresenceMark.BUSY -> "busy"
        else -> null
    }

@Composable
private fun AccountPresence(
    presence: FfiPresenceMark?,
    busy: Boolean,
    onChange: (FfiPresenceMark) -> Unit,
) {
    SettingsCard {
        Column(Modifier.then(settingTarget("presence")).padding(16.dp)) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf(
                        FfiPresenceMark.AVAILABLE to uiLabel("Online"),
                        FfiPresenceMark.AWAY to uiLabel("Away"),
                        FfiPresenceMark.BUSY to ui(R.string.do_not_disturb),
                    )
                    .forEach { (value, label) ->
                        FilterChip(
                            presence == value,
                            { onChange(value) },
                            label = { Text(label) },
                            enabled = !busy,
                        )
                    }
            }
            Text(
                ui(R.string.presence_description),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
