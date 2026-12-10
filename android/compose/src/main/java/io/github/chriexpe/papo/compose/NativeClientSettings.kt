@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.launch

private data class NativeSettingsDestination(
    val title: String,
    val subtitle: String,
    val icon: ImageVector,
)

private val settingsDestinations
    get() =
        listOf(
            NativeSettingsDestination(
                "Appearance",
                ui(R.string.theme_glass_and_conversations),
                Icons.Outlined.Palette,
            ),
            NativeSettingsDestination(
                "Notifications",
                ui(R.string.messages_mentions_and_android_delivery),
                Icons.Outlined.NotificationsNone,
            ),
            NativeSettingsDestination(
                "Language",
                ui(R.string.portugu_s_brasil_and_english),
                Icons.Outlined.Language,
            ),
            NativeSettingsDestination(
                "Links",
                ui(R.string.confirmation_and_trusted_domains),
                Icons.Outlined.OpenInNew,
            ),
            NativeSettingsDestination(
                "Files",
                ui(R.string.downloads_and_save_location),
                Icons.Outlined.Folder,
            ),
            NativeSettingsDestination(
                "Blocked",
                ui(R.string.blocked_people_summary),
                Icons.Outlined.PersonOff,
            ),
            NativeSettingsDestination(
                "Sessions",
                ui(R.string.manage_signed_in_sessions),
                Icons.Outlined.Devices,
            ),
            NativeSettingsDestination(
                "Diagnostics",
                ui(R.string.connection_media_cache_and_app_info),
                Icons.Outlined.MonitorHeart,
            ),
        )

/**
 * Targets share the same controls as ordinary navigation. Bring the exact row into view after the
 * lazy list composes it, then briefly mark the result.
 */
@Composable
internal fun NativeClientSettings(
    server: AccountSettingsDisplay,
    serverKey: String,
    appearance: MessageAppearance,
    avatar: @Composable () -> Unit,
    onBack: () -> Unit,
    onLogout: () -> Unit,
    accountPage: @Composable (() -> Unit, () -> Unit, (String) -> Unit) -> Unit,
    appearancePage: @Composable () -> Unit,
    notificationsPage: @Composable ((String) -> Unit) -> Unit,
    blockedPage: @Composable () -> Unit,
    sessionsPage: @Composable ((String) -> Unit) -> Unit,
    diagnosticsPage: @Composable ((String) -> Unit) -> Unit,
) {
    var page by rememberSaveable(serverKey, server.me) { mutableStateOf("Settings") }
    var query by rememberSaveable { mutableStateOf("") }
    var target by rememberSaveable { mutableStateOf("") }
    val prefs = LocalClientPreferences.current
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    fun open(destination: String, id: String = "") {
        focus.clearFocus()
        keyboard?.hide()
        target = id
        page = destination
    }
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val feedback: (String) -> Unit = { message -> scope.launch { snackbar.showSnackbar(message) } }
    val back: () -> Unit = { if (page == "Settings") onBack() else page = "Settings" }
    BackHandler(page != "Settings" && page != "Account") { back() }
    CompositionLocalProvider(LocalSettingTarget provides target) {
        Box(Modifier.fillMaxSize().testTag("client-settings")) {
            if (page == "Account") accountPage(back, onLogout, feedback)
            else
                Column(Modifier.fillMaxSize()) {
                    SettingsHeader(uiLabel(page), back)
                    when (page) {
                        "Settings" ->
                            NativeClientSettingsHome(
                                server,
                                prefs,
                                appearance,
                                avatar,
                                query,
                                { query = it },
                                ::open,
                                onLogout,
                            )
                        "Appearance" -> appearancePage()
                        "Notifications" -> notificationsPage(feedback)
                        "Language" -> LanguageSettings()
                        "Links" -> LinkSettings()
                        "Files" -> FileSettings(feedback)
                        "Blocked" -> blockedPage()
                        "Sessions" -> sessionsPage(feedback)
                        "Diagnostics" -> diagnosticsPage(feedback)
                    }
                }
            SnackbarHost(
                snackbar,
                Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(12.dp),
            )
        }
    }
}

@Composable
private fun NativeClientSettingsHome(
    server: AccountSettingsDisplay,
    prefs: ClientPreferences,
    appearance: MessageAppearance,
    avatar: @Composable () -> Unit,
    query: String,
    onQueryChange: (String) -> Unit,
    open: (String, String) -> Unit,
    onLogout: () -> Unit,
) {
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item {
            OutlinedTextField(
                query,
                onQueryChange,
                Modifier.fillMaxWidth().testTag("settings-search"),
                placeholder = { Text(ui(R.string.search_settings)) },
                leadingIcon = { Icon(Icons.Outlined.Search, null) },
                trailingIcon = {
                    if (query.isNotBlank())
                        IconButton(onClick = { onQueryChange("") }) {
                            Icon(
                                Icons.Outlined.Close,
                                ui(R.string.clear_settings_search),
                            )
                        }
                },
                singleLine = true,
                shape = RoundedCornerShape(28.dp),
            )
        }
        if (query.isBlank()) {
            item {
                SettingsCard {
                    SettingsLink(
                        server.myName,
                        ui(R.string.profile_presence_and_security),
                        Icons.Outlined.Person,
                        { open("Account", "") },
                        leading = avatar,
                    )
                }
            }
            items(
                settingsDestinations.filter {
                    !server.isDemo || it.title != "Sessions"
                },
                key = { it.title },
            ) { entry ->
                SettingsCard {
                    SettingsLink(
                        uiLabel(entry.title),
                        entry.subtitle,
                        entry.icon,
                        { open(entry.title, "") },
                    )
                }
            }
        } else {
            val words =
                searchFold(query).trim().split(Regex("\\s+")).filter {
                    it.isNotBlank()
                }
            val matches =
                nativeSettingsEntries(server, prefs, appearance).filter { entry ->
                    val haystack =
                        searchFold(
                            "${entry.title} ${entry.summary} ${uiLabel(entry.page)} ${entry.page} ${entry.keywords}"
                        )
                    words.all { haystack.contains(it) }
                }
            items(matches, key = { it.id }) { entry ->
                SettingsCard {
                    val icon =
                        if (entry.page == "Account") Icons.Outlined.Person
                        else settingsDestinations.first { it.title == entry.page }.icon
                    SettingsLink(
                        entry.title,
                        "${uiLabel(entry.page)} · ${entry.summary}",
                        icon,
                        { open(entry.page, entry.id) },
                    )
                }
            }
            if (matches.isEmpty())
                item {
                    Text(
                        ui(R.string.no_matching_settings),
                        Modifier.padding(16.dp),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
        }
        item {
            Text(
                ui(
                    R.string.settings_scope_description,
                    server.name,
                ),
                Modifier.padding(horizontal = 8.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (server.isDemo)
            item {
                TextButton(onClick = onLogout) {
                    Icon(Icons.Outlined.Logout, null)
                    Spacer(Modifier.width(8.dp))
                    Text(ui(R.string.leave_demo))
                }
            }
    }
}
