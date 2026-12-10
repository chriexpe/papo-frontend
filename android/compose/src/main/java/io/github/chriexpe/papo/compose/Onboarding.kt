@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.chrisbanes.haze.hazeSource
import io.github.chriexpe.papo.core.Action

private val Blue = Color(0xFF0A84FF)

@Composable
internal fun Welcome(
    opening: Boolean,
    error: String,
    clearError: () -> Unit,
    onDemo: () -> Unit,
    onRecovery: () -> Unit,
    onConnect: (String) -> Unit,
) {
    Box(Modifier.fillMaxSize().imePadding()) {
        Box(Modifier.fillMaxSize().hazeSource(LocalHaze.current)) {
            Canvas(Modifier.fillMaxSize()) {
                drawCircle(
                    Brush.radialGradient(
                        listOf(Blue.copy(alpha = 0.14f), Color.Transparent),
                        center = Offset(size.width * .8f, size.height * .18f),
                        radius = size.width * .8f,
                    ),
                    radius = size.width,
                    center = Offset(size.width * .8f, size.height * .18f),
                )
            }
        }
        Column(
            Modifier.fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .padding(horizontal = 28.dp)
                .verticalScrollCompat(),
            verticalArrangement = Arrangement.Center,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                BrandMark()
                Text(
                    "papo",
                    fontSize = 28.sp,
                    fontWeight = FontWeight.Bold,
                    letterSpacing = (-1).sp,
                )
            }
            var choosingLanguage by remember { mutableStateOf(false) }
            TextButton(onClick = { choosingLanguage = true }) {
                Icon(Icons.Outlined.Language, null)
                Spacer(Modifier.width(8.dp))
                Text(ui(R.string.language))
            }
            if (choosingLanguage)
                ModalBottomSheet(onDismissRequest = { choosingLanguage = false }) {
                    LanguageSettings()
                    Spacer(Modifier.navigationBarsPadding().height(24.dp))
                }
            Spacer(Modifier.height(32.dp))
            Text(
                ui(R.string.good_conversations_start_here),
                fontSize = 38.sp,
                lineHeight = 43.sp,
                letterSpacing = (-1.5).sp,
                fontWeight = FontWeight.SemiBold,
            )
            Spacer(Modifier.height(16.dp))
            Text(
                ui(R.string.welcome_description),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(40.dp))
            AddServerForm(opening, error, showHeading = false, onConnect = onConnect)
            TextButton(onClick = onRecovery, Modifier.align(Alignment.CenterHorizontally)) {
                Text(ui(R.string.use_a_recovery_link))
            }
            TextButton(onClick = onDemo, Modifier.align(Alignment.CenterHorizontally)) {
                Text(ui(R.string.explore_demo))
            }
            if (error.isNotBlank())
                TextButton(onClick = clearError) { Text(ui(R.string.dismiss_error)) }
            Spacer(Modifier.height(40.dp))
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(
                    Icons.Outlined.Lock,
                    null,
                    Modifier.size(16.dp),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    ui(R.string.your_server_your_community),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
internal fun BrandMark() {
    Box(
        Modifier.size(46.dp).clip(RoundedCornerShape(15.dp)).background(Blue),
        contentAlignment = Alignment.Center,
    ) {
        Icon(Icons.Outlined.Forum, null, Modifier.size(26.dp), Color.White)
    }
}

@Composable
internal fun AddServerForm(
    opening: Boolean,
    error: String,
    modifier: Modifier = Modifier,
    showHeading: Boolean = true,
    onConnect: (String) -> Unit,
) {
    var address by rememberSaveable { mutableStateOf("") }
    val keyboard = LocalSoftwareKeyboardController.current
    Column(modifier, verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (showHeading) {
            Text(
                ui(R.string.add_a_server),
                style = MaterialTheme.typography.headlineMedium,
                fontWeight = FontWeight.SemiBold,
            )
            Text(
                ui(R.string.enter_the_address_shared_by_your_community),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        OutlinedTextField(
            address,
            { address = it },
            label = { Text(ui(R.string.server_address)) },
            supportingText = { Text(ui(R.string.use_the_address_shared_by_your_community)) },
            leadingIcon = { Icon(Icons.Outlined.Dns, null) },
            singleLine = true,
            keyboardOptions =
                KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { keyboard?.hide() }),
            shape = RoundedCornerShape(18.dp),
            modifier = Modifier.fillMaxWidth(),
            enabled = !opening,
        )
        if (error.isNotBlank())
            Text(
                error,
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodyMedium,
            )
        Button(
            onClick = { onConnect(address.trim()) },
            enabled = address.isNotBlank() && !opening,
            modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp),
            contentPadding = PaddingValues(16.dp),
        ) {
            if (opening) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            else {
                Icon(Icons.Outlined.Add, null, Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Text(ui(R.string.add_server))
            }
        }
    }
}

/** Legacy callers keep the original renderer only until their production SDK cutover. */
@Composable
internal fun Authentication(
    server: ServerState,
    appError: String,
    onBack: () -> Unit,
    onSwitch: () -> Unit,
    onRecovery: () -> Unit,
    command: (Action) -> Unit,
) {
    var registration by rememberSaveable(server.url) { mutableStateOf(false) }
    AuthenticationForm(
        identity = server.url,
        name = server.name,
        address = server.url,
        fields =
            when {
                server.screen == "starting" -> SignInFields.CONNECTING
                server.locked -> SignInFields.SERVER_PASSWORD
                server.screen == "needs_server" -> SignInFields.SERVER_NAME
                else -> SignInFields.ACCOUNT
            },
        busy = server.busy,
        error = appError.ifBlank { server.error },
        title =
            when {
                server.locked -> ui(R.string.a_little_privacy)
                server.screen == "needs_server" -> ui(R.string.make_it_yours)
                else -> ui(R.string.welcome_to_1_s, server.name)
            },
        registration = registration,
        onRegistration = { registration = it },
        showRegistration = server.screen == "auth" && !server.locked,
        showRecovery = server.screen == "auth" && !server.locked,
        onBack = onBack,
        onSwitch = onSwitch,
        onRecovery = onRecovery,
        onSubmit = { username, password ->
            command(
                when {
                    server.locked -> Action.Unlock(password)
                    server.screen == "needs_server" -> Action.CreateServer(username)
                    registration -> Action.Register(username, password)
                    else -> Action.Login(username, password)
                }
            )
        },
    )
}

@Composable
internal fun Modifier.verticalScrollCompat(): Modifier =
    this.then(Modifier.verticalScroll(androidx.compose.foundation.rememberScrollState()))
