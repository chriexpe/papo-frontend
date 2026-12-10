package io.github.chriexpe.papo.compose

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import dev.chrisbanes.haze.HazeState
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** Production native forms with deterministic inputs; no alternate SDK application or transport. */
class AccountSettingsUiTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun resources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    @Test
    fun originalProfileSaveKeepsUntouchedFieldsDistinctFromAnExplicitEmptyEdit() {
        val fields = ProfileFormFields()
        val busy = mutableStateOf(false)
        var submitted: List<String?>? = null
        compose.setContent {
            MaterialTheme {
                CompositionLocalProvider(LocalHaze provides HazeState()) {
                    NativeAccountSettings(
                        server =
                            AccountSettingsDisplay(
                                "person",
                                "Community",
                                "Member",
                                "member",
                                false,
                            ),
                        fields = fields,
                        loaded =
                            AccountProfileDisplay("Member", "member", "Status", "About", "", null),
                        loading = false,
                        error = "",
                        busy = busy.value,
                        onLoad = {},
                        onSave = {
                            submitted =
                                listOf(fields.nickname, fields.status, fields.about, fields.typing)
                            busy.value = true
                        },
                        onPresence = {},
                        onPickAvatar = {},
                        onPickBanner = {},
                        onRemoveBanner = {},
                        onChangePassword = { _, _ -> },
                        avatar = {},
                        banner = {},
                        onBack = {},
                        onLogout = {},
                    )
                }
            }
        }
        compose.onNodeWithTag("save-account").assertIsNotEnabled()
        compose.onNodeWithTag("account-nickname").performScrollTo().performTextReplacement("")
        compose.onNodeWithTag("save-account").performClick()
        compose.runOnIdle { assertEquals(listOf("", null, null, null), submitted) }
        compose.onNodeWithTag("account-nickname").assertIsNotEnabled()
        compose.onNodeWithTag("save-account").assertDoesNotExist()
    }

    @Test
    fun sessionRefreshDoesNotReplayAnUnconfirmedRevocationOrTreatMissingRowsAsEmpty() {
        val rows = mutableStateOf<List<ConnectedSessionRow>?>(null)
        var refreshed = 0
        var revoked = 0
        compose.setContent {
            MaterialTheme {
                CompositionLocalProvider(LocalHaze provides HazeState()) {
                    ConnectedSessionSettings(
                        serverName = "Community",
                        sessions = rows.value,
                        busy = false,
                        error = ui(R.string.sdk_session_end_unconfirmed),
                        onReload = { refreshed++ },
                        onEnd = { revoked++ },
                        canEnd = { false },
                    )
                }
            }
        }
        compose
            .onNodeWithText(ui(R.string.the_server_returned_no_active_sessions))
            .assertDoesNotExist()
        compose.runOnIdle { rows.value = listOf(ConnectedSessionRow("opaque-connection", "", "")) }
        compose.onNodeWithText(ui(R.string.end_session)).assertIsNotEnabled()
        compose.onNodeWithText(ui(R.string.refresh_sessions)).performScrollTo().performClick()
        compose.runOnIdle {
            assertEquals(1, refreshed)
            assertEquals(0, revoked)
            rows.value = emptyList()
        }
        compose.onNodeWithText(ui(R.string.the_server_returned_no_active_sessions)).assertExists()
    }
}
