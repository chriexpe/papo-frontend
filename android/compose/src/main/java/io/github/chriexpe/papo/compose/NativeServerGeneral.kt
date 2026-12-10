@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.papo.sdk.SecretBytes
import com.papo.sdk.generated.*
import dev.chrisbanes.haze.hazeSource

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeGeneralAdministration(
    server: NativeAdministrationServerDisplay,
    ui: NativeAdministrationPageDisplay,
    onDirty: (Boolean) -> Unit,
    onSaved: () -> Unit,
    onSave: (String, Boolean, String?, () -> Unit) -> Unit,
    onPick: () -> Unit,
    imageEditor: @Composable () -> Unit,
) {
    var name by rememberSaveable { mutableStateOf(server.name) }
    var public by rememberSaveable { mutableStateOf(server.serverPublic) }
    var password by remember { mutableStateOf("") }
    val dirty = name != server.name || public != server.serverPublic || password.isNotEmpty()
    SideEffect { onDirty(dirty) }
    val invalid =
        (public == false && server.serverPublic == true || password.isNotEmpty()) &&
            !administrationPasswordAccepts(SecretBytes(password.encodeToByteArray()))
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
                    onPick,
                    leading = { server.icon(Modifier.size(64.dp)) },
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
                enabled = !ui.busy && ui.canSubmit,
                isError = !administrationTextAccepts(FfiAdministrationText.SERVER_NAME, name),
            )
        }
        item {
            SettingsCard {
                Column(Modifier.padding(horizontal = 16.dp).then(settingTarget("server-access"))) {
                    public?.let { current ->
                        AdministrationToggle(
                            ui(R.string.public_server),
                            current,
                            !ui.busy && ui.canSubmit,
                        ) {
                            public = it
                        }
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
        if (public == false)
            item {
                OutlinedTextField(
                    password,
                    { password = it },
                    Modifier.fillMaxWidth().then(settingTarget("server-password")),
                    singleLine = true,
                    enabled = !ui.busy && ui.canSubmit,
                    visualTransformation = PasswordVisualTransformation(),
                    label = {
                        Text(
                            if (server.serverPublic == true) ui(R.string.server_password)
                            else ui(R.string.new_password_optional)
                        )
                    },
                    isError = invalid,
                    supportingText = {
                        Text(
                            if (invalid) ui(R.string.sdk_admin_password_rules)
                            else ui(R.string.leave_empty_to_keep_the_current_password)
                        )
                    },
                )
            }
        item {
            Button(
                enabled =
                    dirty &&
                        administrationTextAccepts(FfiAdministrationText.SERVER_NAME, name) &&
                        !invalid &&
                        public != null &&
                        !ui.busy &&
                        ui.canSubmit,
                onClick = {
                    val current = public
                    if (current != null)
                        onSave(name, current, password.takeIf { it.isNotEmpty() }) {
                            password = ""
                            onSaved()
                        }
                },
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
            ) {
                Text(ui(R.string.save_server))
            }
        }
    }
    imageEditor()
}
