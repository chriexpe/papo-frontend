@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.hazeSource

@Composable
internal fun NativeAccountSettings(
    server: AccountSettingsDisplay,
    fields: ProfileFormFields,
    loaded: AccountProfileDisplay?,
    loading: Boolean,
    error: String,
    busy: Boolean,
    onLoad: () -> Unit,
    onSave: () -> Unit,
    onPresence: (String) -> Unit,
    onPickAvatar: () -> Unit,
    onPickBanner: () -> Unit,
    onRemoveBanner: () -> Unit,
    onChangePassword: (String, () -> Unit) -> Unit,
    avatar: @Composable (Modifier) -> Unit,
    banner: @Composable (Modifier) -> Unit,
    onBack: () -> Unit,
    onLogout: () -> Unit,
) {
    // Native form fields survive recreation with the original account owner.
    val nickname = fields.nickname
    val status = fields.status
    val about = fields.about
    val typing = fields.typing
    var discard by remember { mutableStateOf(false) }
    var logout by remember { mutableStateOf(false) }
    var passwordDialog by remember { mutableStateOf(false) }
    // Credentials live only in this composition, never in saved instance state or preferences.
    var password by remember { mutableStateOf("") }
    var repeatPassword by remember { mutableStateOf("") }
    val target = LocalSettingTarget.current
    val list = rememberLazyListState()
    LaunchedEffect(target, loaded != null, loading, error) {
        val base = 2 + (if (loading) 1 else 0) + (if (error.isNotBlank()) 1 else 0)
        val index =
            when (target) {
                "avatar",
                "banner",
                "remove-banner" -> 1
                "nickname" -> base + 1
                "status" -> base + 2
                "about" -> base + 3
                "presence" -> base + 5
                "typing" -> base + 7
                "password",
                "logout" -> base + 10
                else -> -1
            }
        if (index >= 0 && (loaded != null || index == 1)) list.scrollToItem(index)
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
            if (dirty) discard = true
            else {
                fields.clearFields()
                onBack()
            }
        }
    }
    BackHandler { back() }
    Column(Modifier.fillMaxSize()) {
        SettingsHeader(uiLabel("Account"), back) {
            if (busy)
                CircularProgressIndicator(Modifier.padding(12.dp).size(24.dp), strokeWidth = 2.dp)
            else
                FilledTonalButton(
                    enabled = dirty && loaded != null,
                    onClick = onSave,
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
                NativeAccountProfilePreview(
                    avatar = avatar,
                    banner = banner,
                    displayName = nickname ?: loaded?.nickname ?: server.myName,
                    username = loaded?.username ?: server.username,
                    statusMessage = status ?: loaded?.statusMessage.orEmpty(),
                )
            }
            item {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(
                        modifier = Modifier.then(settingTarget("avatar")),
                        enabled = !busy && loaded != null,
                        onClick = onPickAvatar,
                    ) {
                        Text(ui(R.string.change_photo))
                    }
                    if (!server.isDemo)
                        OutlinedButton(
                            modifier = Modifier.then(settingTarget("banner")),
                            enabled = !busy && loaded != null,
                            onClick = onPickBanner,
                        ) {
                            Text(ui(R.string.change_banner))
                        }
                    if (server.hasBanner)
                        TextButton(
                            modifier = Modifier.then(settingTarget("remove-banner")),
                            enabled = !busy,
                            onClick = onRemoveBanner,
                        ) {
                            Text(ui(R.string.remove_banner))
                        }
                }
            }
            if (loading)
                item {
                    LinearProgressIndicator(
                        Modifier.fillMaxWidth().semantics {
                            contentDescription = ui(R.string.loading_account)
                        }
                    )
                }
            if (error.isNotBlank())
                item {
                    SettingsError(
                        error,
                        if (loaded == null) onLoad else null,
                    )
                }
            if (loaded != null) {
                item { SettingsLabel(ui(R.string.profile_on_1_s, server.name)) }
                item {
                    OutlinedTextField(
                        nickname ?: loaded!!.nickname,
                        { fields.nickname = it },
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
                        status ?: loaded!!.statusMessage,
                        { fields.status = it },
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
                        about ?: loaded!!.description,
                        { fields.about = it },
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
                    NativeAccountPresence(loaded!!.presence, busy, onPresence)
                }
                item { SettingsLabel(ui(R.string.when_you_type)) }
                item {
                    OutlinedTextField(
                        typing ?: loaded!!.typing,
                        { fields.typing = it },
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
                        Text(
                            "•••  ${nickname ?: loaded!!.nickname} ${ (typing ?: loaded!!.typing).ifBlank {ui(R.string.is_typing)} }",
                            Modifier.padding(16.dp),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
            if (!server.isDemo) {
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
                            ui(R.string.end_this_account_s_session_on_1_s, server.name),
                            Icons.Outlined.Logout,
                            { if (!busy) logout = true },
                            target = "logout",
                        )
                    }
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
                        fields.clearFields()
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
            text = { Text(ui(R.string.you_ll_need_to_sign_in_again_on_1_s, server.name)) },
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
    if (passwordDialog)
        AlertDialog(
            onDismissRequest = {
                if (!busy) {
                    passwordDialog = false
                    password = ""
                    repeatPassword = ""
                }
            },
            title = { Text(ui(R.string.change_password)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(
                        ui(
                            R.string.change_password_description,
                            server.name,
                        )
                    )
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
                        onChangePassword(password) {
                            password = ""
                            repeatPassword = ""
                            passwordDialog = false
                        }
                    },
                ) {
                    Text(if (busy) ui(R.string.changing) else ui(R.string.change_password))
                }
            },
            dismissButton = {
                TextButton(
                    enabled = !busy,
                    onClick = {
                        passwordDialog = false
                        password = ""
                        repeatPassword = ""
                    },
                ) {
                    Text(ui(R.string.cancel))
                }
            },
        )
}
