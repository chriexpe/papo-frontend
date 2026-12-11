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
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.papo.sdk.SecretBytes
import com.papo.sdk.generated.FfiPatchServerRequest
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** A server name's longest length, in characters (the backend's). */
private const val SERVER_NAME_MOST = 32

/** A server password's shortest length, in characters. */
private const val SERVER_PASSWORD_LEAST = 8

/**
 * The server's name, picture and access. Only what changed is sent (`patchServer`), so a new name
 * never touches the picture, access or password; the picture is cut and uploaded by the SDK.
 */
@Composable
internal fun GeneralServerSettings(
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
