@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp

/** Field selection is native presentation; authentication readiness remains in the SDK. */
internal enum class SignInFields {
    ACCOUNT,
    SERVER_PASSWORD,
    SERVER_NAME,
    CONNECTING,
}

@Composable
internal fun AuthenticationForm(
    identity: String,
    name: String,
    address: String,
    fields: SignInFields,
    busy: Boolean,
    error: String,
    registration: Boolean,
    onRegistration: (Boolean) -> Unit,
    onBack: () -> Unit,
    onSwitch: () -> Unit,
    onRecovery: () -> Unit,
    onSubmit: (String, String) -> Unit,
    initialUsername: String = "",
    showRegistration: Boolean = true,
    showRecovery: Boolean = true,
    submitLabel: String? = null,
) {
    var username by rememberSaveable(identity) { mutableStateOf(initialUsername) }
    var password by remember(identity) { mutableStateOf("") }
    Column(
        Modifier.fillMaxSize()
            .imePadding()
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(24.dp)
            .verticalScrollCompat(),
        verticalArrangement = Arrangement.Center,
    ) {
        BrandMark()
        Spacer(Modifier.height(32.dp))
        Text(
            if (fields == SignInFields.SERVER_PASSWORD) ui(R.string.a_little_privacy)
            else if (fields == SignInFields.SERVER_NAME) ui(R.string.make_it_yours)
            else ui(R.string.welcome_to_1_s, name),
            style = MaterialTheme.typography.headlineLarge,
            fontWeight = FontWeight.SemiBold,
        )
        Text(
            address,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(vertical = 12.dp),
        )
        if (fields == SignInFields.CONNECTING) {
            LinearProgressIndicator(Modifier.fillMaxWidth().padding(vertical = 20.dp))
            Text(
                ui(R.string.connecting_to_your_server),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        } else {
            if (fields != SignInFields.SERVER_PASSWORD)
                OutlinedTextField(
                    username,
                    { username = it },
                    label = {
                        Text(
                            if (fields == SignInFields.SERVER_NAME) ui(R.string.server_name)
                            else ui(R.string.username)
                        )
                    },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth().testTag("sign-in-username"),
                    enabled = !busy,
                    shape = RoundedCornerShape(16.dp),
                )
            if (fields != SignInFields.SERVER_NAME)
                OutlinedTextField(
                    password,
                    { password = it },
                    label = {
                        Text(
                            if (fields == SignInFields.SERVER_PASSWORD) ui(R.string.server_password)
                            else ui(R.string.password)
                        )
                    },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    modifier =
                        Modifier.fillMaxWidth().padding(top = 12.dp).testTag("sign-in-password"),
                    enabled = !busy,
                    shape = RoundedCornerShape(16.dp),
                )
            if (error.isNotBlank())
                Text(
                    error,
                    color = MaterialTheme.colorScheme.error,
                    modifier = Modifier.padding(vertical = 12.dp),
                )
            Button(
                onClick = {
                    onSubmit(username, password)
                    password = ""
                },
                enabled =
                    !busy &&
                        (if (fields == SignInFields.SERVER_PASSWORD) password.isNotBlank()
                        else if (fields == SignInFields.SERVER_NAME) username.isNotBlank()
                        else username.isNotBlank() && password.isNotBlank()),
                modifier =
                    Modifier.fillMaxWidth()
                        .padding(top = 24.dp)
                        .heightIn(min = 52.dp)
                        .testTag("sign-in-submit"),
            ) {
                if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                else
                    Text(
                        submitLabel
                            ?: if (fields == SignInFields.SERVER_PASSWORD)
                                ui(R.string.unlock_server)
                            else if (fields == SignInFields.SERVER_NAME) ui(R.string.create_server)
                            else if (registration) ui(R.string.create_account)
                            else ui(R.string.sign_in)
                    )
            }
            if (showRegistration && fields == SignInFields.ACCOUNT)
                TextButton(
                    onClick = { onRegistration(!registration) },
                    Modifier.align(Alignment.CenterHorizontally),
                    enabled = !busy,
                ) {
                    Text(
                        if (registration) ui(R.string.already_have_an_account_sign_in)
                        else ui(R.string.new_here_create_an_account)
                    )
                }
        }
        if (showRecovery && fields == SignInFields.ACCOUNT)
            TextButton(onClick = onRecovery, Modifier.align(Alignment.CenterHorizontally)) {
                Text(ui(R.string.use_a_recovery_link))
            }
        TextButton(
            onClick = onSwitch,
            Modifier.align(Alignment.CenterHorizontally).padding(top = 20.dp),
        ) {
            Text(ui(R.string.connect_to_another_server))
        }
        TextButton(onClick = onBack, Modifier.align(Alignment.CenterHorizontally)) {
            Text(ui(R.string.your_servers))
        }
    }
}
