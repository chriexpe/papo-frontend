@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import dev.chrisbanes.haze.HazeState

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeServerSettingsSheet(
    account: Any,
    manageWebhooks: Boolean?,
    onDismiss: () -> Unit,
    page:
        @Composable
        (
            String,
            String,
            (String) -> Unit,
            (Boolean) -> Unit,
            () -> Unit,
            (String, String) -> Unit,
        ) -> Unit,
    token: @Composable () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    val ui = remember(account) { NativeAdministrationFeedback(snackbar, scope) }
    var mounted by remember(account) { mutableStateOf(true) }
    DisposableEffect(account) { onDispose { mounted = false } }
    val busy = ui.busy
    var pages by rememberSaveable(account) { mutableStateOf(listOf("Settings")) }
    var pageRevision by rememberSaveable(account) { mutableLongStateOf(0L) }
    var dirtyPages by rememberSaveable(account) { mutableStateOf(emptyList<String>()) }
    var query by rememberSaveable { mutableStateOf("") }
    var target by rememberSaveable { mutableStateOf("") }
    var discard by remember { mutableStateOf(false) }
    val holder = rememberSaveableStateHolder()
    val route = pages.last()
    val originRevision = pageRevision
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    fun pop() {
        // Positive ACK may retire its original form, but cannot navigate a newer route.
        if (!mounted || pageRevision != originRevision || pages.lastOrNull() != route) return
        ui.leave?.invoke()
        holder.removeState(route)
        dirtyPages = dirtyPages - route
        pageRevision++
        if (pages.size > 1) pages = pages.dropLast(1) else onDismiss()
    }
    fun back() {
        if (!ui.busy) {
            if (route in dirtyPages) discard = true else pop()
        }
    }
    fun open(page: String, id: String = "") {
        if (!mounted || ui.busy || pageRevision != originRevision || pages.lastOrNull() != route)
            return
        focus.clearFocus()
        keyboard?.hide()
        target = id
        pages = pages + page
        pageRevision++
    }
    val dirty: (Boolean) -> Unit = { value ->
        if (mounted && pageRevision == originRevision && pages.lastOrNull() == route) {
            if (value && route !in dirtyPages) dirtyPages = dirtyPages + route
            else if (!value && route in dirtyPages) dirtyPages = dirtyPages - route
        }
    }
    val saved: () -> Unit = {
        pop()
    }
    Dialog(
        onDismissRequest = ::back,
        properties =
            DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        val haze = remember { HazeState() }
        CompositionLocalProvider(
            LocalSettingTarget provides target,
            LocalHaze provides haze,
            LocalNativeAdministrationFeedback provides ui,
        ) {
            Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                Box(
                    Modifier.fillMaxSize()
                        .navigationBarsPadding()
                        .imePadding()
                        .testTag("server-settings")
                ) {
                    Column(Modifier.fillMaxSize()) {
                        val title =
                            when {
                                route == "Settings" -> ui(R.string.server_settings)
                                route.startsWith("Channel/") -> ui(R.string.edit_channel)
                                route.startsWith("Access/") -> ui(R.string.channel_access)
                                route.startsWith("RolePeople/") -> ui(R.string.role_members)
                                route.startsWith("Role/") -> ui(R.string.edit_role)
                                route.startsWith("Webhook/") -> ui(R.string.webhook_edit_identity)
                                else -> uiLabel(route)
                            }
                        SettingsHeader(
                            title,
                            ::back,
                            close = route == "Settings",
                            enabled = !busy,
                        ) {
                            if (busy)
                                CircularProgressIndicator(
                                    Modifier.padding(12.dp).size(24.dp),
                                    strokeWidth = 2.dp,
                                )
                        }
                        if (ui.error.isNotBlank())
                            SettingsError(
                                ui.error,
                                if (!ui.busy && !ui.loading) ui.refresh else null,
                            )
                        if (ui.loading)
                            LinearProgressIndicator(
                                Modifier.fillMaxWidth().testTag("administration-loading")
                            )
                        holder.SaveableStateProvider(route) {
                            if (
                                (route == "Webhooks" ||
                                    route == "New webhook" ||
                                    route.startsWith("Webhook/")) && manageWebhooks == false
                            )
                                SettingsError(ui(R.string.webhook_permission_denied))
                            else page(route, query, { query = it }, dirty, saved, ::open)
                        }
                    }
                    SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).padding(12.dp))
                }
                token()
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
